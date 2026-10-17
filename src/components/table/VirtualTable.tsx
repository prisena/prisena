import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";
import { clamp } from "../../shared/math";
import { useObservedSize } from "../../shared/useObservedSize";
import { useI18n } from "../../i18n";
import {
  TABLE_HEIGHT,
  VIRTUAL_LINES_OVERSCAN,
  VIRTUAL_TABLE_OVERSCAN,
} from "./tableGeometry";
import {
  nextVirtualRowIndex,
  orderVirtualRows,
  resolveColumnWidths,
  type ColumnWidthInput,
  type VirtualHierarchicalSort,
  type VirtualRowKey,
  type VirtualSortDirection,
  type VirtualSortValue,
} from "./virtualTableModel";
import { cx } from "../../shared/classNames";
import type { LevelTone } from "../primitives/levelTone";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { hasVisibleGridRow } from "./gridVisibility";
import { PluginPerformanceContextCache } from "../../api/pluginPerformance";
import { scrollGesturePerformance, type ScrollGridKind } from "./scrollGesturePerformance";

export type { VirtualSortValue } from "./virtualTableModel";

export type VirtualColumnTone =
  | "metadata"
  | "encoded"
  | "derived"
  | LevelTone;

export interface VirtualColumn<T> {
  key: string;
  label: ReactNode;
  /** Starting width. Pixel strings remain supported so existing column declarations stay compact. */
  width: number | `${number}px`;
  /** Minimum width for automatic layout and manual resizing. */
  minWidth?: number;
  /** Automatic layout ceiling; manual resizing can grow beyond it. */
  maxWidth?: number;
  /** Explicitly owns spare viewport width; later columns never grow implicitly. */
  grow?: number;
  align?: "start" | "end";
  /** Sorting is opt-in and always uses source data, never rendered React nodes. */
  sortValue?(item: T): VirtualSortValue;
  /**
   * Accessible name when the visible label is not plain text.
   *
   * A plain-string `label` is already the accessible name, so it is the
   * default. Only a `label` carrying markup — an icon, a tone chip — needs
   * this, and the `key` fallback stays as the last resort. Restating a plain
   * label here is the same string twice with nothing keeping them in step.
   */
  accessibilityLabel?: string;
  /**
   * Optional structural-evidence tone. This is presentation metadata only:
   * visible labels and icons remain the authoritative, accessible identity.
   */
  tone?: VirtualColumnTone;
  render(item: T, index: number): ReactNode;
}

export type ViewportHeight = number | "fill";

/** Where one row sits in a tree the table presents (`role="treegrid"`). */
export interface VirtualTreeRow {
  /** 1 for a root. */
  readonly level: number;
  /** Present for a group: whether its children are shown. */
  readonly expanded?: boolean;
}

interface VirtualTableProps<T> {
  columns: VirtualColumn<T>[];
  rows: readonly T[];
  rowKey(item: T, index: number): string | number;
  /** Sort siblings while keeping each visible hierarchy subtree contiguous. */
  hierarchicalSort?: VirtualHierarchicalSort<T>;
  /**
   * Presents the rows as one tree (`role="treegrid"`): each row states its
   * level and, for a group, whether it is expanded. Pairs with
   * `hierarchicalSort` and `onSelect`, which make the rows keyboard rows.
   */
  treeRow?(item: T): VirtualTreeRow;
  /**
   * A key on the active row the table does not handle itself, such as Left
   * and Right in a tree: return the key of the row to move to, `true` when
   * the key was handled where it is, or `false` to leave it.
   */
  onRowKey?(item: T, key: string): VirtualRowKey | boolean;
  /**
   * Leading columns that stay in view while the table scrolls sideways, such
   * as a wide catalog's name column. The rows keep their grid; the frozen
   * cells are drawn over the cells that pass beneath them.
   */
  frozenColumns?: number;
  height?: ViewportHeight;
  rowHeight?: number;
  selectedKey?: string | number | null;
  onSelect?(item: T): void;
  emptyLabel?: string;
  /**
   * The control that moves this table's window, rendered in the status strip.
   *
   * The table owns the strip; the caller owns paging. Passing the control in
   * rather than building it here is what let the two live on one line without
   * either component learning the other's job.
   */
  windowControls?: ReactNode;
  ariaLabel: string;
  /** Restores a remembered position; live virtualization still follows the viewport locally. */
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
  /** Diagnostic-only callback after a real row intersects the committed viewport. */
  visibleRowsProbe?: { pending(): boolean; committed(): void };
  /** Closed, data-free category; no row, offset or source identity is recorded. */
  performanceKind?: ScrollGridKind;
}

export function VirtualTable<T>({
  columns,
  rows,
  rowKey,
  hierarchicalSort,
  treeRow,
  onRowKey,
  frozenColumns = 0,
  height = TABLE_HEIGHT.virtual,
  rowHeight = 32,
  selectedKey,
  onSelect,
  emptyLabel,
  windowControls,
  ariaLabel,
  scrollTop: restoredScrollTop,
  onScrollTopChange,
  visibleRowsProbe,
  performanceKind = "document",
}: VirtualTableProps<T>) {
  const { t } = useI18n();
  // Native scrolling keeps its exact offset; React only owns which rows exist.
  const scrollTopRef = useRef(restoredScrollTop ?? 0);
  const [sort, setSort] = useState<SortState | null>(null);
  const [activeRowKey, setActiveRowKey] = useState<string | number | null>(
    () => selectedKey ?? null,
  );
  const [manualWidths, setManualWidths] = useState<Record<string, number>>({});
  const tableId = useId().replaceAll(":", "");
  const tableRef = useRef<HTMLDivElement>(null);
  const viewportRef = useRef<HTMLDivElement>(null);
  const scrollPerformanceKey = useRef<object>({});
  const [scrollContexts] = useState(() => new PluginPerformanceContextCache());
  const headerRef = useRef<HTMLDivElement>(null);
  // Set while a pointer is pressed inside the table, so the focus that press
  // brings does not scroll the active row back into view under the pointer.
  const pointerFocusRef = useRef(false);
  const resizeRef = useRef<ResizeGesture | null>(null);
  const columnContractRef = useRef<VirtualColumnContract[]>([]);
  const fillsContainer = height === "fill";
  const viewportHeight = useObservedSize(viewportRef, {
    enabled: fillsContainer,
    fallback: {
      width: 0,
      height: typeof height === "number" ? height : TABLE_HEIGHT.virtual,
    },
  }).height;
  // The body's own width, inside its vertical scrollbar, so columns that grow
  // to fill it never push a sideways scroll of the scrollbar's width.
  const availableWidth = useObservedSize(viewportRef).width;
  // One scroller owns both axes, so both its scrollbars sit on the table's
  // visible edges however wide the columns run; the header is sticky inside
  // it and moves with the rows natively. Two measurements follow from that:
  // the header's own height, which the rows sit below, and — for a sized body
  // — its sideways scrollbar, added below the rows rather than taken out of
  // them so a window drawn whole never grows a vertical scroll.
  const [chrome, setChrome] = useState({ header: 0, sidewaysBar: 0 });
  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport) return;
    const header = headerRef.current?.offsetHeight ?? 0;
    const sidewaysBar = fillsContainer ? 0 : viewport.offsetHeight - viewport.clientHeight;
    if (header !== chrome.header || sidewaysBar !== chrome.sidewaysBar) setChrome({ header, sidewaysBar });
  });
  // The rows' own height: a sized body's is its `height`; a filling body's is
  // what its header leaves.
  const rowsHeight = fillsContainer ? Math.max(rowHeight, viewportHeight - chrome.header) : viewportHeight;
  const visibleCount = Math.ceil(rowsHeight / rowHeight) + VIRTUAL_TABLE_OVERSCAN * 2;
  const windowAt = (offset: number) => {
    const start = Math.max(0, Math.floor(offset / rowHeight) - VIRTUAL_TABLE_OVERSCAN);
    return { start, end: Math.min(rows.length, start + visibleCount) };
  };
  const [rowWindow, setRowWindow] = useState(() => windowAt(restoredScrollTop ?? 0));
  const requestedWindowRef = useRef(rowWindow);
  const updateScrollWindow = (offset: number): boolean => {
    scrollTopRef.current = offset;
    const next = windowAt(offset);
    const previous = requestedWindowRef.current;
    if (next.start === previous.start && next.end === previous.end) return false;
    requestedWindowRef.current = next;
    setRowWindow(next);
    return true;
  };
  useEffect(() => {
    const owner = tableRef.current?.ownerDocument;
    if (!owner) return;
    const release = () => { pointerFocusRef.current = false; };
    // A press can end outside the table or in a control that stops bubbling.
    // Use this table's document so detached editor windows also clear it.
    owner.addEventListener("pointerup", release, true);
    owner.addEventListener("pointercancel", release, true);
    owner.defaultView?.addEventListener("blur", release);
    return () => {
      owner.removeEventListener("pointerup", release, true);
      owner.removeEventListener("pointercancel", release, true);
      owner.defaultView?.removeEventListener("blur", release);
      release();
    };
  }, []);
  const frozen = (position: number) => position < frozenColumns;
  useEffect(() => {
    const nextContract = columns.map(columnContract);
    if (sameColumnContracts(columnContractRef.current, nextContract)) return;
    columnContractRef.current = nextContract;
    const byKey = new Map(columns.map((column) => [column.key, column]));
    setManualWidths((current) => {
      const next: Record<string, number> = {};
      let changed = false;
      for (const [key, width] of Object.entries(current)) {
        const column = byKey.get(key);
        if (!column) {
          changed = true;
          continue;
        }
        const bounds = columnBounds(column);
        const normalized = Math.max(width, bounds.min);
        next[key] = normalized;
        if (normalized !== width) changed = true;
      }
      return changed ? next : current;
    });
    setSort((current) => current && !byKey.get(current.key)?.sortValue ? null : current);
  });
  useLayoutEffect(() => {
    if (restoredScrollTop === undefined || !viewportRef.current) return;
    if (viewportRef.current.scrollTop !== restoredScrollTop) {
      viewportRef.current.scrollTop = restoredScrollTop;
    }
    updateScrollWindow(viewportRef.current.scrollTop);
  }, [restoredScrollTop]);
  // Geometry and a replacement page can change the window without a scroll
  // event. Read the browser's current (possibly clamped) offset before paint.
  useLayoutEffect(() => {
    updateScrollWindow(viewportRef.current?.scrollTop ?? scrollTopRef.current);
  }, [rowHeight, rowsHeight, rows.length]);
  const { start, end } = rowWindow;
  const activeSortColumn = sort
    ? columns.find((column) => column.key === sort.key && column.sortValue)
    : undefined;
  const orderedRows = useMemo(
    () => orderVirtualRows({
      rows,
      rowKey,
      sortValue: activeSortColumn?.sortValue,
      direction: sort?.direction ?? "ascending",
      hierarchy: hierarchicalSort,
    }),
    [activeSortColumn, hierarchicalSort, rowKey, rows, sort?.direction],
  );
  const visible = useMemo(
    () => orderedRows.slice(start, end),
    [orderedRows, start, end],
  );
  const observeVisibleRows = () => {
    try {
      // Parent props can survive completion/expiry while child-only scrolls
      // rerender. Check the live probe before touching any DOM geometry.
      if (!visibleRowsProbe?.pending() || columns.length === 0 || visible.length === 0) return;
      const viewport = viewportRef.current;
      if (!viewport) return;
      const headerHeight = headerRef.current?.offsetHeight ?? 0;
      const bodyHeight = viewport.clientHeight - headerHeight;
      const firstVisible = Math.max(start, Math.floor(viewport.scrollTop / rowHeight));
      const afterVisible = Math.min(end, Math.ceil((viewport.scrollTop + bodyHeight) / rowHeight));
      if (hasVisibleGridRow(viewport, headerHeight, firstVisible, afterVisible, tableId)) {
        visibleRowsProbe.committed();
      }
    } catch { /* diagnostics only: DOM inspection cannot fail a render */ }
  };
  useLayoutEffect(observeVisibleRows);
  useEffect(() => {
    const key = scrollPerformanceKey.current;
    return () => scrollGesturePerformance.dispose(key);
  }, []);
  const widths = useMemo(
    () => resolveColumnWidths(columnWidthInputs(columns, manualWidths), availableWidth),
    [availableWidth, columns, manualWidths],
  );
  const template = widths.items.map((column) => `${column.width}px`).join(" ");
  // Sticky cells use the resolved tracks' cumulative widths. The browser
  // pins them during native scrolling without waiting for a scroll callback
  // or invalidating inherited styles on every pixel of movement.
  const frozenOffsets: number[] = [];
  let frozenWidth = 0;
  for (const [position, column] of widths.items.entries()) {
    if (!frozen(position)) break;
    frozenOffsets.push(frozenWidth);
    frozenWidth += column.width;
  }
  const activeIndexHintRef = useRef(0);
  const requestedActiveIndex = activeRowKey === null
    ? -1
    : orderedRows.findIndex(({ row, sourceIndex }) => (
        rowKey(row, sourceIndex) === activeRowKey
      ));
  const selectedIndex = selectedKey === null || selectedKey === undefined
    ? -1
    : orderedRows.findIndex(({ row, sourceIndex }) => (
        rowKey(row, sourceIndex) === selectedKey
      ));
  const activeIndex = orderedRows.length === 0
    ? -1
    : requestedActiveIndex >= 0
      ? requestedActiveIndex
      : selectedIndex >= 0
        ? selectedIndex
        : clamp(activeIndexHintRef.current, 0, orderedRows.length - 1);
  const activeEntry = activeIndex >= 0 ? orderedRows[activeIndex] : undefined;
  const resolvedActiveKey = activeEntry
    ? rowKey(activeEntry.row, activeEntry.sourceIndex)
    : null;
  const activeRowId = activeIndex >= start && activeIndex < end
    ? `${tableId}-row-${activeIndex}`
    : undefined;
  activeIndexHintRef.current = Math.max(0, activeIndex);

  useEffect(() => {
    if (selectedKey === null || selectedKey === undefined) return;
    setActiveRowKey(selectedKey);
  }, [selectedKey]);

  useEffect(() => {
    if (activeRowKey === resolvedActiveKey) return;
    setActiveRowKey(resolvedActiveKey);
  }, [activeRowKey, resolvedActiveKey]);

  const resetScroll = () => {
    if (viewportRef.current) viewportRef.current.scrollTop = 0;
    updateScrollWindow(0);
    onScrollTopChange?.(0);
  };

  const materializeRow = (index: number) => {
    const viewport = viewportRef.current;
    const scrollTop = viewport?.scrollTop ?? scrollTopRef.current;
    // What the rows can show: the body below its sticky header.
    const measuredHeight = viewport ? viewport.clientHeight - chrome.header : rowsHeight;
    const rowTop = index * rowHeight;
    const rowBottom = rowTop + rowHeight;
    const nextScrollTop = rowTop < scrollTop
      ? rowTop
      : rowBottom > scrollTop + measuredHeight
        ? Math.max(0, rowBottom - measuredHeight)
        : scrollTop;
    if (viewport && viewport.scrollTop !== nextScrollTop) {
      viewport.scrollTop = nextScrollTop;
    }
    const actualScrollTop = viewport?.scrollTop ?? nextScrollTop;
    updateScrollWindow(actualScrollTop);
    if (actualScrollTop !== scrollTop) {
      onScrollTopChange?.(actualScrollTop);
    }
  };

  const activateRow = (index: number) => {
    const entry = orderedRows[index];
    if (!entry) return;
    activeIndexHintRef.current = index;
    setActiveRowKey(rowKey(entry.row, entry.sourceIndex));
    materializeRow(index);
  };

  const toggleSort = (column: VirtualColumn<T>) => {
    if (!column.sortValue) return;
    setSort((current) => current?.key === column.key
      ? {
          key: column.key,
          direction: current.direction === "ascending" ? "descending" : "ascending",
        }
      : { key: column.key, direction: "ascending" });
    resetScroll();
  };

  const setColumnWidth = (column: VirtualColumn<T>, width: number) => {
    const bounds = columnBounds(column);
    setManualWidths((current) => ({
      ...current,
      [column.key]: Math.max(width, bounds.min),
    }));
  };

  const beginResize = (
    event: ReactPointerEvent<HTMLDivElement>,
    column: VirtualColumn<T>,
  ) => {
    event.preventDefault();
    event.stopPropagation();
    const bounds = columnBounds(column);
    const measuredWidth = event.currentTarget.parentElement?.getBoundingClientRect().width;
    const fallbackWidth = widths.byKey[column.key] ?? bounds.initial;
    resizeRef.current = {
      key: column.key,
      pointerId: event.pointerId,
      startX: event.clientX,
      startWidth: measuredWidth && measuredWidth > 0 ? measuredWidth : fallbackWidth,
    };
    event.currentTarget.setPointerCapture(event.pointerId);
  };

  const continueResize = (
    event: ReactPointerEvent<HTMLDivElement>,
    column: VirtualColumn<T>,
  ) => {
    const gesture = resizeRef.current;
    if (!gesture || gesture.key !== column.key || gesture.pointerId !== event.pointerId) return;
    setColumnWidth(column, gesture.startWidth + event.clientX - gesture.startX);
  };

  const finishResize = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (resizeRef.current?.pointerId === event.pointerId) resizeRef.current = null;
  };

  return (
    <div
      className={cx("virtual-table", fillsContainer && "is-fill", frozenColumns > 0 && "has-frozen-columns")}
      ref={tableRef}
      role={treeRow ? "treegrid" : onSelect ? "grid" : "table"}
      aria-label={ariaLabel}
      aria-colcount={columns.length}
      aria-rowcount={rows.length + 1}
      aria-activedescendant={onSelect ? activeRowId : undefined}
      tabIndex={onSelect ? 0 : undefined}
      onPointerDownCapture={() => { pointerFocusRef.current = true; }}
      onFocus={(event) => {
        if (!onSelect || event.target !== event.currentTarget || activeIndex < 0) return;
        // A press focuses the table on its way to a click, which selects the
        // row it lands on; scrolling the old active row into view first moved
        // the rows out from under the pointer and the click was lost.
        if (pointerFocusRef.current) return;
        materializeRow(activeIndex);
      }}
      onKeyDown={(event) => {
        if (!onSelect || event.target !== event.currentTarget || activeIndex < 0) return;
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          event.stopPropagation();
          if (activeEntry) onSelect(activeEntry.row);
          return;
        }
        const outcome = activeEntry && onRowKey ? onRowKey(activeEntry.row, event.key) : false;
        if (outcome !== false) {
          event.preventDefault();
          event.stopPropagation();
          if (outcome === true) return;
          const target = orderedRows.findIndex(({ row, sourceIndex }) => rowKey(row, sourceIndex) === outcome);
          if (target >= 0) activateRow(target);
          return;
        }
        const nextIndex = nextVirtualRowIndex(
          activeIndex,
          event.key,
          orderedRows.length,
          Math.max(1, Math.floor(rowsHeight / rowHeight)),
        );
        if (nextIndex === null) return;
        event.preventDefault();
        event.stopPropagation();
        activateRow(nextIndex);
      }}
    >
      <div
        className="virtual-table__viewport"
        ref={viewportRef}
        style={{
          height: typeof height === "number" ? height + chrome.header + chrome.sidewaysBar : undefined,
          // Native scrolling (a focused control or link) clears the sticky
          // header; what clears the frozen columns is each unfrozen cell's
          // own margin (table.css), since padding here would cover them too.
          ...(chrome.header > 0 ? { scrollPaddingTop: chrome.header } : {}),
          ...(frozenWidth > 0 ? { "--virtual-table-frozen-width": `${frozenWidth}px` } : {}),
        }}
        onScroll={(event) => {
          const next = event.currentTarget.scrollTop;
          // Existing overscan rows can become visible without another commit.
          if (!updateScrollWindow(next)) observeVisibleRows();
          onScrollTopChange?.(next);
          const context = scrollContexts.get(performanceKind === "runResult" ? "query"
            : performanceKind === "preview" ? "dataPreview" : "metadataPreview");
          scrollGesturePerformance.processedScroll(scrollPerformanceKey.current,
            context?.sampleJobFrames === false ? undefined : context, performanceKind);
        }}
      >
        <div
          className="virtual-table__content"
          style={{ minWidth: widths.total, width: widths.total }}
        >
          <div className="virtual-table__header" role="row" aria-rowindex={1} ref={headerRef} style={{ gridTemplateColumns: template }}>
            {columns.map((column, position) => {
              const isActiveSort = sort?.key === column.key && Boolean(column.sortValue);
              const sortDirection = isActiveSort ? sort.direction : undefined;
              const accessibleName = columnAccessibleName(column);
              const bounds = columnBounds(column);
              const resolvedWidth = Math.round(widths.byKey[column.key] ?? bounds.initial);
              return (
                <div
                  className={cx(
                    "virtual-table__cell",
                    "virtual-table__cell--header",
                    column.align === "end" && "is-number",
                    column.tone && `is-tone-${column.tone}`,
                    frozen(position) && "is-frozen",
                  )}
                  data-column-tone={column.tone}
                  style={frozen(position) ? { left: frozenOffsets[position] } : undefined}
                  role="columnheader"
                  aria-sort={column.sortValue ? (sortDirection ?? "none") : undefined}
                  key={column.key}
                >
                  {column.sortValue ? (
                    <button
                      type="button"
                      className="virtual-table__sort-button"
                      aria-label={t(hierarchicalSort
                        ? "table.sortStructureColumn"
                        : "table.sortColumn", { column: accessibleName })}
                      onClick={() => toggleSort(column)}
                    >
                      <span className="virtual-table__header-label" title={accessibleName}>{column.label}</span>
                      <span className={cx("virtual-table__sort-indicator", isActiveSort && "is-active")} aria-hidden="true">
                        <WorkbenchIcon name={sortDirection === "ascending" ? "arrowUp" : sortDirection === "descending" ? "arrowDown" : "sortable"} />
                      </span>
                    </button>
                  ) : (
                    <span className="virtual-table__header-label" title={accessibleName}>{column.label}</span>
                  )}
                  <div
                    className="virtual-table__resize-handle"
                    role="separator"
                    aria-orientation="vertical"
                    aria-label={t("table.resizeColumn", { column: accessibleName })}
                    aria-valuemin={bounds.min}
                    aria-valuenow={resolvedWidth}
                    tabIndex={0}
                    onDoubleClick={() => {
                      setManualWidths((current) => {
                        const next = { ...current };
                        delete next[column.key];
                        return next;
                      });
                    }}
                    onPointerDown={(event) => beginResize(event, column)}
                    onPointerMove={(event) => continueResize(event, column)}
                    onPointerUp={finishResize}
                    onPointerCancel={finishResize}
                    onLostPointerCapture={finishResize}
                    onKeyDown={(event) => {
                      const measuredWidth = event.currentTarget.parentElement?.getBoundingClientRect().width;
                      const currentWidth = measuredWidth && measuredWidth > 0
                        ? measuredWidth
                        : resolvedWidth;
                      const step = event.shiftKey ? 40 : 12;
                      let next: number | null = null;
                      if (event.key === "ArrowLeft") next = currentWidth - step;
                      if (event.key === "ArrowRight") next = currentWidth + step;
                      if (event.key === "Home") next = bounds.min;
                      if (next === null) return;
                      event.preventDefault();
                      event.stopPropagation();
                      setColumnWidth(column, next);
                    }}
                  />
                </div>
              );
            })}
          </div>
          {rows.length === 0 ? (
            // Centred in the visible body, not across columns that may run
            // past it.
            <div className="empty-table" style={availableWidth > 0 ? { width: availableWidth } : undefined}>
              {emptyLabel ?? t("table.noRows")}
            </div>
          ) : (
            <div className="virtual-table__spacer" style={{ height: rows.length * rowHeight }}>
              {visible.map(({ row, sourceIndex }, relativeIndex) => {
                const index = start + relativeIndex;
                const key = rowKey(row, sourceIndex);
                const tree = treeRow?.(row);
                return (
                  <div
                    id={`${tableId}-row-${index}`}
                    className={cx(
                      "virtual-table__row",
                      // The band follows the row's place in the table, not
                      // its place among the rows drawn: the slice starts
                      // wherever the scroll puts it, and a stripe keyed on
                      // `:nth-child` swapped every band when it started odd.
                      index % 2 === 1 && "is-alternate",
                      selectedKey === key && "is-selected",
                      resolvedActiveKey === key && "is-focused",
                    )}
                    role="row"
                    aria-rowindex={index + 2}
                    aria-level={tree?.level}
                    aria-expanded={tree?.expanded}
                    aria-selected={selectedKey !== undefined && selectedKey !== null
                      ? selectedKey === key
                      : undefined}
                    key={key}
                    onClick={(event) => {
                      if (!onSelect || isInteractiveDescendant(event.currentTarget, event.target)) return;
                      activateRow(index);
                      onSelect(row);
                      tableRef.current?.focus({ preventScroll: true });
                    }}
                    style={{
                      gridTemplateColumns: template,
                      height: rowHeight,
                      transform: `translateY(${index * rowHeight}px)`,
                    }}
                  >
                    {columns.map((column, position) => (
                      <div
                        className={cx(
                          "virtual-table__cell",
                          column.align === "end" && "is-number",
                          column.tone && `is-tone-${column.tone}`,
                          frozen(position) && "is-frozen",
                        )}
                        data-column-tone={column.tone}
                        style={frozen(position) ? { left: frozenOffsets[position] } : undefined}
                        role={onSelect ? "gridcell" : "cell"}
                        key={column.key}
                      >
                        {column.render(row, sourceIndex)}
                      </div>
                    ))}
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>
      {/* The window's own controls, on the edge the reader's eye already ends
        * at — and nothing else.
        *
        * What used to sit beside them was the same window stated twice more: a
        * row count the host already declares (a card's coverage chip, a panel's
        * subtitle) and a DOM count built from the virtualiser's overscan slice,
        * which is why it never matched what was on screen and why, on a card
        * sized to its whole window, it printed the first number again. A table
        * that cannot move its window draws no rail at all. */}
      {windowControls && (
        <div className="virtual-table__status">
          <span className="virtual-table__window-controls">{windowControls}</span>
        </div>
      )}
      {/* Sort is already visible in the header's arrow and readable from
        * `aria-sort`, so it costs no line here. Neither of those announces,
        * though, and the sort button's own name does not change when it is
        * pressed — so the statement stays, out of sight.
        *
        * Mounted always, holding an empty string until there is something to
        * say. A live region created in the same commit as its first text is
        * not announced, which is why the first sort of a session used to be
        * silent. */}
      <span className="visually-hidden" role="status" aria-atomic="true">
        {activeSortColumn && sort
          ? t(hierarchicalSort ? "table.sortedStructure" : "table.sortedWindow", {
              column: columnAccessibleName(activeSortColumn),
              direction: t(sort.direction === "ascending"
                ? "table.ascending"
                : "table.descending"),
            })
          : ""}
      </span>
    </div>
  );
}

interface SortState {
  key: string;
  direction: VirtualSortDirection;
}

interface ResizeGesture {
  key: string;
  pointerId: number;
  startX: number;
  startWidth: number;
}

const DEFAULT_MIN_COLUMN_WIDTH = 56;
const DEFAULT_MAX_COLUMN_WIDTH = 640;
const DEFAULT_COLUMN_WIDTH = 140;

interface VirtualColumnContract {
  key: string;
  minimum: number;
  maximum: number;
  initial: number;
  grow: number;
  sortable: boolean;
}

/**
 * The name a screen reader reads for a column, in the order a caller means it:
 * an explicit override, then the visible label when it is already plain text,
 * and only then the `key` — which is a developer identifier, not prose.
 */
function columnAccessibleName<T>(column: VirtualColumn<T>): string {
  if (column.accessibilityLabel) return column.accessibilityLabel;
  return typeof column.label === "string" ? column.label : column.key;
}

function columnContract<T>(column: VirtualColumn<T>): VirtualColumnContract {
  const bounds = columnBounds(column);
  return {
    key: column.key,
    minimum: bounds.min,
    maximum: bounds.max,
    initial: bounds.initial,
    grow: column.grow ?? 0,
    sortable: Boolean(column.sortValue),
  };
}

function sameColumnContracts(
  left: readonly VirtualColumnContract[],
  right: readonly VirtualColumnContract[],
): boolean {
  return left.length === right.length && left.every((column, index) => {
    const candidate = right[index];
    return column.key === candidate.key
      && column.minimum === candidate.minimum
      && column.maximum === candidate.maximum
      && column.initial === candidate.initial
      && column.grow === candidate.grow
      && column.sortable === candidate.sortable;
  });
}

function isInteractiveDescendant(currentTarget: HTMLElement, target: EventTarget) {
  if (target === currentTarget) return false;
  const element = target as HTMLElement;
  return typeof element.closest === "function" && Boolean(element.closest(
    "button, a, input, select, textarea, [role='button'], [role='link']",
  ));
}

function columnBounds<T>(column: VirtualColumn<T>) {
  const rawWidth = typeof column.width === "number"
    ? column.width
    : Number.parseFloat(column.width);
  const min = Math.max(40, column.minWidth ?? DEFAULT_MIN_COLUMN_WIDTH);
  const max = Math.max(min, column.maxWidth ?? DEFAULT_MAX_COLUMN_WIDTH);
  const initial = clamp(
    Number.isFinite(rawWidth) ? rawWidth : DEFAULT_COLUMN_WIDTH,
    min,
    max,
  );
  return { initial, min, max };
}

function columnWidthInputs<T>(
  columns: readonly VirtualColumn<T>[],
  manualWidths: Record<string, number>,
): ColumnWidthInput[] {
  return columns.map((column) => {
    const bounds = columnBounds(column);
    return {
      key: column.key,
      initial: bounds.initial,
      min: bounds.min,
      max: bounds.max,
      grow: column.grow ?? 0,
      ...(manualWidths[column.key] !== undefined ? { manual: manualWidths[column.key] } : {}),
    };
  });
}

interface VirtualLinesProps {
  text: string;
  ariaLabel: string;
  height?: ViewportHeight;
  rowHeight?: number;
  /**
   * One line the reader asked to see, by its index: brought to the middle of
   * the viewport when it changes and marked as current.
   */
  markedLine?: number | null;
}

export function VirtualLines({ text, ariaLabel, height = TABLE_HEIGHT.rawLines, rowHeight = 24, markedLine = null }: VirtualLinesProps) {
  const lines = useMemo(() => text.split("\n"), [text]);
  const [scrollTop, setScrollTop] = useState(0);
  const viewportRef = useRef<HTMLDivElement>(null);
  const marked = markedLine !== null && markedLine >= 0 && markedLine < lines.length ? markedLine : null;
  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    if (marked === null || !viewport) return;
    const top = Math.max(0, marked * rowHeight - Math.max(0, viewport.clientHeight - rowHeight) / 2);
    viewport.scrollTop = top;
    setScrollTop(viewport.scrollTop);
  }, [marked, rowHeight]);
  const fillsContainer = height === "fill";
  const viewportHeight = useObservedSize(viewportRef, {
    enabled: fillsContainer,
    fallback: {
      width: 0,
      height: typeof height === "number" ? height : TABLE_HEIGHT.rawLines,
    },
  }).height;
  const start = Math.max(
    0,
    Math.floor(scrollTop / rowHeight) - VIRTUAL_LINES_OVERSCAN,
  );
  const end = Math.min(
    lines.length,
    start + Math.ceil(viewportHeight / rowHeight) + VIRTUAL_LINES_OVERSCAN * 2,
  );

  return (
    <div
      ref={viewportRef}
      className={cx("plan-code", fillsContainer && "is-fill")}
      aria-label={ariaLabel}
      tabIndex={0}
      style={{ height: fillsContainer ? undefined : height }}
      onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)}
    >
      <div className="plan-code__spacer" style={{ height: lines.length * rowHeight }}>
        {lines.slice(start, end).map((line, offset) => {
          const index = start + offset;
          const indent = line.length - line.trimStart().length;
          const colon = line.indexOf(":");
          return (
            <div
              className={cx("plan-line", index === marked && "is-marked")}
              key={`${index}-${line}`}
              aria-current={index === marked ? "true" : undefined}
              style={{ height: rowHeight, transform: `translateY(${index * rowHeight}px)` }}
            >
              <span className="plan-line__no">{String(index + 1).padStart(2, "0")}</span>
              <span className="plan-line__branch">{indent > 0 ? "·".repeat(Math.ceil(indent / 2)) : ""}</span>
              {colon > -1 ? (
                <span>
                  <b>{line.slice(indent, colon)}</b>
                  <span>{line.slice(colon)}</span>
                </span>
              ) : (
                <span>{line.trimStart()}</span>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
