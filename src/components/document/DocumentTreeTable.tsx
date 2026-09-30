import { useId, useMemo, useReducer, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import type { Formatters } from "../../format";
import type { DocumentBlock, DocumentOperationRef, DocumentTreeTableRow } from "../../types";
import { AccountCard } from "../primitives/AccountCard";
import type { AccountCoverage } from "../primitives/accountEvidence";
import { CollapseGlyph, DisclosureGlyph, ExpandGlyph } from "../primitives/Glyphs";
import type { OverviewDetailTone } from "../primitives/OverviewDetailCard";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { VirtualTable, type VirtualColumn } from "../table/VirtualTable";
import { clamp } from "../../shared/math";
import { documentColumnTone, documentColumnWidth } from "./documentColumns";
import { DocumentIconGlyph } from "./documentMarks";
import type { DocumentVisual } from "./documentIcons";
import {
  indexTreeTable,
  initialTreeTableState,
  reduceTreeTable,
  treeTableActivation,
  treeTableGroups,
  treeTableIsGroup,
  treeTableKeyIntent,
  treeTableMatches,
  visibleTreeTableRows,
  type TreeTableAction,
  type TreeTableIndex,
  type TreeTableState,
} from "./documentTreeTableModel";
import {
  DocumentLink,
  DocumentValueView,
  documentValueSortKey,
  documentValueText,
  type DocumentLinkOpener,
} from "./documentValues";

/**
 * One `treeTable` block as an Account Grid card (ADR-0155 decision 5): a
 * table whose rows nest, drawn on the one virtualised table.
 *
 * The first column carries the tree: each row is indented by its depth, a
 * group has a disclosure, the row's icon and its first cell's words follow,
 * and a row that links somewhere opens it from its words, from a click on
 * the row, or from Enter. The rows are a `treegrid`: Up and Down move, Left
 * closes a group or moves to its parent, Right opens a group or moves into
 * it. A sort orders siblings and keeps every subtree under its parent
 * (`hierarchicalSort`). A filter (when the block offers one) keeps the rows
 * whose words match and every ancestor of a match, and says how many match.
 * The header stays in place while the rows scroll in the card's own
 * viewport, which holds the rows shown up to sixteen and keeps a large tree
 * virtualised, and the tree column stays in view while a wide table
 * scrolls sideways.
 */

const ROW_HEIGHT = 30;
/** The rows the viewport shows before it scrolls. */
const VIEWPORT_ROWS = 16;

type TreeTableBlock = Extract<DocumentBlock, { type: "treeTable" }>;

/** A stable identity per decoded row list, so a re-projected block starts afresh. */
const ROWS_IDENTITY = new WeakMap<readonly DocumentTreeTableRow[], number>();
let nextRowsIdentity = 0;

export function treeTableRowsIdentity(rows: readonly DocumentTreeTableRow[]): number {
  let identity = ROWS_IDENTITY.get(rows);
  if (identity === undefined) {
    nextRowsIdentity += 1;
    identity = nextRowsIdentity;
    ROWS_IDENTITY.set(rows, identity);
  }
  return identity;
}

/**
 * A starting width for one column from the words it holds: the tree column
 * makes room for depth, and a list column for its tokens side by side.
 */
function columnWidth(
  position: number,
  column: TreeTableBlock["columns"][number],
  rows: readonly DocumentTreeTableRow[],
  t: ReturnType<typeof useI18n>["t"],
  formats: Formatters,
): number {
  return documentColumnWidth(
    column.label,
    rows.map((row) => row.cells[position]),
    t,
    formats,
    position === 0 ? 360 : column.kind === "list" ? 360 : 240,
    // Indentation, a disclosure and the row's icon before the words.
    position === 0 ? (index) => (rows[index]!.depth - 1) * 2.3 + 6 : undefined,
  );
}

function numeric(kind: string): boolean {
  return kind === "number" || kind === "bytes" || kind === "duration" || kind === "compressionRatio";
}

export function DocumentTreeTableCard({ id, title, block, index, busy, actions, visual }: {
  id: string;
  title: string;
  block: TreeTableBlock;
  index: number;
  /** The page is being projected again; its next window is on its way. */
  busy: boolean;
  actions: {
    readonly openLink?: DocumentLinkOpener;
    readonly canRead?: (operation: DocumentOperationRef) => boolean;
    readonly pageTable?: (blockIndex: number, direction: "more" | "previous") => void;
  };
  visual: DocumentVisual<OverviewDetailTone>;
}) {
  const { t, formats } = useI18n();
  const tree = useMemo(() => indexTreeTable(block.rows), [block.rows]);
  const [state, dispatch] = useReducer(
    (current: TreeTableState, action: TreeTableAction) => reduceTreeTable(current, action, tree),
    block.expanded,
    (expansion) => initialTreeTableState(tree, expansion),
  );
  const visible = useMemo(() => visibleTreeTableRows(tree, state), [tree, state]);
  const groups = useMemo(() => treeTableGroups(tree), [tree]);
  const filtering = state.filter.trim() !== "";
  const matches = useMemo(
    () => (filtering ? treeTableMatches(tree, state.filter).size : 0),
    [filtering, tree, state.filter],
  );
  const openLink = actions.openLink;
  const rowLabel = (row: DocumentTreeTableRow) => {
    const first = row.cells[0];
    return first === undefined ? row.id : documentValueText(first, t, formats);
  };
  const toggle = (row: DocumentTreeTableRow) => dispatch({ type: "toggle", id: row.id });
  const widths = useMemo(
    () => block.columns.map((column, position) => columnWidth(position, column, block.rows, t, formats)),
    [block.columns, block.rows, formats, t],
  );
  const columns = block.columns.map((column, position): VirtualColumn<DocumentTreeTableRow> => ({
    key: `${position}:${column.id}`,
    label: column.label,
    ...(column.tone === undefined ? {} : { tone: documentColumnTone(column.tone) }),
    width: widths[position]!,
    minWidth: position === 0 ? 160 : 64,
    maxWidth: 640,
    grow: position === 0 ? 1 : undefined,
    align: numeric(column.kind) ? "end" : undefined,
    sortValue: (row) => documentValueSortKey(row.cells[position]!),
    accessibilityLabel: column.label,
    render: position === 0
      ? (row) => (
        <TreeTableFieldCell
          row={row}
          tree={tree}
          expanded={state.expanded.has(row.id)}
          label={rowLabel(row)}
          onToggle={() => toggle(row)}
          openLink={openLink}
        />
      )
      : (row) => <DocumentValueView value={row.cells[position]!} openLink={openLink} />,
  }));

  const total = block.total ?? block.rows.length;
  const coverage: AccountCoverage = total > block.rows.length
    ? { kind: "complete", retained: block.rows.length, of: total }
    : { kind: "complete", retained: block.rows.length };
  const more = block.more && (actions.canRead?.(block.more) ?? false) && actions.pageTable ? block.more : null;
  const statusId = `${useId().replaceAll(":", "")}-status`;
  // The viewport holds the rows shown, up to its bound: a frame taller than
  // its rows would declare evidence the card does not have.
  const height = clamp(visible.length, 1, VIEWPORT_ROWS) * ROW_HEIGHT;
  const expandedCount = [...state.expanded].filter((group) => groups.has(group)).length;

  return (
    <AccountCard id={id} icon={visual.icon} tone={visual.tone} title={title} bodyKind="collection"
      coverage={coverage} provenance={block.provenance ?? "decoderNative"} wide>
      {block.rows.length === 0
        ? <p className="document-state" role="status">{t("document.tableEmpty")}</p>
        : (
          <div className="account-collection document-tree-table" aria-busy={busy || undefined}>
            <div className="document-tree-table__toolbar">
              {block.filterable && (
                <div className="document-tree-table__filter" role="search">
                  <WorkbenchIcon name="filter" />
                  <input
                    type="search"
                    value={state.filter}
                    placeholder={t("document.treeTableFilterPlaceholder")}
                    aria-label={t("document.treeTableFilter", { title })}
                    aria-describedby={statusId}
                    onChange={(event) => dispatch({ type: "filter", text: event.target.value })}
                    onKeyDown={(event) => {
                      if (event.key !== "Escape" || state.filter === "") return;
                      event.preventDefault();
                      event.stopPropagation();
                      dispatch({ type: "filter", text: "" });
                    }}
                  />
                  <span className="document-tree-table__count" aria-hidden="true">
                    {filtering ? formats.number(matches) : formats.number(block.rows.length)}
                  </span>
                </div>
              )}
              {/* Mounted always, so the first filter of a session is announced. */}
              <span id={statusId} className="visually-hidden" role="status" aria-atomic="true">
                {filtering
                  ? matches === 0
                    ? t("document.treeTableNoMatch")
                    : t("document.treeTableMatches", {
                      count: formats.number(matches),
                      total: formats.number(block.rows.length),
                    })
                  : ""}
              </span>
              {groups.size > 0 && (
                <div className="document-tree-table__controls segmented-control" role="group" aria-label={t("document.treeTableDisclosure", { title })}>
                  <button
                    type="button"
                    disabled={expandedCount === groups.size}
                    onClick={() => dispatch({ type: "expandAll" })}
                  ><ExpandGlyph /><span>{t("document.treeTableExpandAll")}</span></button>
                  <button
                    type="button"
                    disabled={expandedCount === 0}
                    onClick={() => dispatch({ type: "collapseAll" })}
                  ><CollapseGlyph /><span>{t("document.treeTableCollapseAll")}</span></button>
                </div>
              )}
              {more && (
                <button
                  type="button"
                  className="document-action document-tree-table__more"
                  disabled={busy}
                  onClick={() => actions.pageTable?.(index, "more")}
                >{t("document.treeTableMore")}</button>
              )}
            </div>
            {visible.length === 0
              ? <p className="document-state" role="status">{t("document.treeTableNoMatch")}</p>
              : (
                <VirtualTable
                  ariaLabel={title}
                  columns={columns}
                  rows={visible}
                  rowKey={(row) => row.id}
                  hierarchicalSort={{ parentKey: (row) => row.parentId ?? null }}
                  treeRow={(row) => ({
                    level: row.depth,
                    ...(treeTableIsGroup(tree, row.id) ? { expanded: state.expanded.has(row.id) } : {}),
                  })}
                  onRowKey={(row, key) => {
                    const intent = treeTableKeyIntent(tree, state, visible, row, key);
                    if (intent === null) return false;
                    if (intent.kind === "focus") return intent.id;
                    dispatch({ type: intent.kind, id: intent.id });
                    return true;
                  }}
                  onSelect={(row) => {
                    // A link the Session cannot follow now leaves a group's disclosure.
                    if (treeTableActivation(tree, row) === "open" && row.link && openLink) {
                      openLink(row.link, rowLabel(row));
                    } else if (treeTableIsGroup(tree, row.id)) {
                      toggle(row);
                    }
                  }}
                  height={height}
                  rowHeight={ROW_HEIGHT}
                  frozenColumns={1}
                />
              )}
          </div>
        )}
    </AccountCard>
  );
}

/**
 * The tree column's cell: indentation, a group's disclosure, the row's icon,
 * then its first cell's words, which open the row's link when it has one.
 */
function TreeTableFieldCell({ row, tree, expanded, label, onToggle, openLink }: {
  row: DocumentTreeTableRow;
  tree: TreeTableIndex;
  expanded: boolean;
  label: string;
  onToggle: () => void;
  openLink?: DocumentLinkOpener;
}): ReactNode {
  const { t } = useI18n();
  const cell = row.cells[0];
  const group = treeTableIsGroup(tree, row.id);
  return (
    <div className="document-tree-table__field" style={{ paddingInlineStart: `${(row.depth - 1) * 16}px` }}>
      {group ? (
        <button
          type="button"
          className="document-tree-table__disclosure"
          tabIndex={-1}
          aria-expanded={expanded}
          aria-label={t(expanded ? "document.treeTableCollapse" : "document.treeTableExpand", { label })}
          title={t(expanded ? "document.treeTableCollapse" : "document.treeTableExpand", { label })}
          onClick={(event) => {
            event.stopPropagation();
            onToggle();
          }}
        ><DisclosureGlyph expanded={expanded} /></button>
      ) : <span className="document-tree-table__disclosure is-leaf" aria-hidden="true" />}
      <DocumentIconGlyph name={row.icon} />
      {cell === undefined ? null : row.link && cell.kind === "text"
        ? <DocumentLink label={cell.value} target={row.link} mark={cell.mark} openLink={openLink} />
        : <DocumentValueView value={cell} openLink={openLink} />}
    </div>
  );
}
