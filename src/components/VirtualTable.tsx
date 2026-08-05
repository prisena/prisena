import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";
import { clamp } from "../shared/math";
import { useObservedSize } from "../shared/useObservedSize";
import { useI18n } from "../i18n";
import {
  TABLE_HEIGHT,
  VIRTUAL_LINES_OVERSCAN,
  VIRTUAL_TABLE_OVERSCAN,
} from "./tableGeometry";
import {
  orderVirtualRows,
  type VirtualHierarchicalSort,
  type VirtualSortDirection,
  type VirtualSortValue,
} from "./virtualTableModel";

export type { VirtualSortValue } from "./virtualTableModel";

export interface VirtualColumn<T> {
  key: string;
  label: ReactNode;
  /** Starting width. Pixel strings remain supported so existing column declarations stay compact. */
  width: number | `${number}px`;
  /** Width constraints also bound pointer and keyboard resizing. */
  minWidth?: number;
  maxWidth?: number;
  /** Explicitly owns spare viewport width; later columns never grow implicitly. */
  grow?: number;
  align?: "start" | "end";
  /** Sorting is opt-in and always uses source data, never rendered React nodes. */
  sortValue?(item: T): VirtualSortValue;
  /** Accessible name when the visible label is not plain text. Defaults to `key`. */
  accessibilityLabel?: string;
  render(item: T, index: number): ReactNode;
}

export type ViewportHeight = number | "fill";

interface VirtualTableProps<T> {
  columns: VirtualColumn<T>[];
  rows: T[];
  rowKey(item: T, index: number): string | number;
  /** Sort siblings while keeping each visible hierarchy subtree contiguous. */
  hierarchicalSort?: VirtualHierarchicalSort<T>;
  height?: ViewportHeight;
  rowHeight?: number;
  selectedKey?: string | number | null;
  onSelect?(item: T): void;
  emptyLabel?: string;
  ariaLabel: string;
  /** Restores a remembered position; live virtualization still follows the viewport locally. */
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
}

export function VirtualTable<T>({
  columns,
  rows,
  rowKey,
  hierarchicalSort,
  height = TABLE_HEIGHT.virtual,
  rowHeight = 32,
  selectedKey,
  onSelect,
  emptyLabel,
  ariaLabel,
  scrollTop: restoredScrollTop,
  onScrollTopChange,
}: VirtualTableProps<T>) {
  const { formats, t } = useI18n();
  const [internalScrollTop, setInternalScrollTop] = useState(
    () => restoredScrollTop ?? 0,
  );
  const [sort, setSort] = useState<SortState | null>(null);
  const [focusedRowKey, setFocusedRowKey] = useState<string | number | null>(null);
  const [manualWidths, setManualWidths] = useState<Record<string, number>>({});
  const viewportRef = useRef<HTMLDivElement>(null);
  const horizontalRef = useRef<HTMLDivElement>(null);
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
  const availableWidth = useObservedSize(horizontalRef).width;
  const scrollTop = internalScrollTop;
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
        const normalized = clamp(width, bounds.min, bounds.max);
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
    setInternalScrollTop((current) => (
      current === restoredScrollTop ? current : restoredScrollTop
    ));
  }, [restoredScrollTop]);
  const overscan = VIRTUAL_TABLE_OVERSCAN;
  const start = Math.max(0, Math.floor(scrollTop / rowHeight) - overscan);
  const visibleCount = Math.ceil(viewportHeight / rowHeight) + overscan * 2;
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
  const end = Math.min(orderedRows.length, start + visibleCount);
  const visible = useMemo(
    () => orderedRows.slice(start, end),
    [orderedRows, start, end],
  );
  const widths = useMemo(
    () => resolveColumnWidths(columns, manualWidths, availableWidth),
    [availableWidth, columns, manualWidths],
  );
  const template = widths.items.map((column) => `${column.width}px`).join(" ");
  const visibleKeys = visible.map(({ row, sourceIndex }) => rowKey(row, sourceIndex));
  const tabbableRowKey = onSelect
    ? visibleKeys.find((key) => key === focusedRowKey)
      ?? visibleKeys.find((key) => key === selectedKey)
      ?? visibleKeys[0]
    : undefined;

  const resetScroll = () => {
    if (viewportRef.current) viewportRef.current.scrollTop = 0;
    setInternalScrollTop(0);
    onScrollTopChange?.(0);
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
      [column.key]: clamp(width, bounds.min, bounds.max),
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
      className={`virtual-table${fillsContainer ? " is-fill" : ""}`}
      role="table"
      aria-label={ariaLabel}
      aria-colcount={columns.length}
      aria-rowcount={rows.length + 1}
    >
      <div className="virtual-table__horizontal" ref={horizontalRef}>
        <div
          className="virtual-table__content"
          style={{ minWidth: widths.total, width: widths.total }}
        >
          <div className="virtual-table__header" role="row" style={{ gridTemplateColumns: template }}>
            {columns.map((column) => {
              const isActiveSort = sort?.key === column.key && Boolean(column.sortValue);
              const sortDirection = isActiveSort ? sort.direction : undefined;
              const accessibleName = column.accessibilityLabel ?? column.key;
              const bounds = columnBounds(column);
              const resolvedWidth = Math.round(widths.byKey[column.key] ?? bounds.initial);
              return (
                <div
                  className={`virtual-table__cell virtual-table__cell--header ${column.align === "end" ? "is-number" : ""}`}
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
                      <span className="virtual-table__header-label">{column.label}</span>
                      <span className={`virtual-table__sort-indicator${isActiveSort ? " is-active" : ""}`} aria-hidden="true">
                        {sortDirection === "ascending" ? "↑" : sortDirection === "descending" ? "↓" : "↕"}
                      </span>
                    </button>
                  ) : (
                    <span className="virtual-table__header-label">{column.label}</span>
                  )}
                  <div
                    className="virtual-table__resize-handle"
                    role="separator"
                    aria-orientation="vertical"
                    aria-label={t("table.resizeColumn", { column: accessibleName })}
                    aria-valuemin={bounds.min}
                    aria-valuemax={bounds.max}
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
                      if (event.key === "End") next = bounds.max;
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
          <div
            className="virtual-table__viewport"
            ref={viewportRef}
            style={{ height: fillsContainer ? undefined : height }}
            onScroll={(event) => {
              const next = event.currentTarget.scrollTop;
              setInternalScrollTop(next);
              onScrollTopChange?.(next);
            }}
          >
            {rows.length === 0 ? (
              <div className="empty-table">{emptyLabel ?? t("table.noRows")}</div>
            ) : (
              <div className="virtual-table__spacer" style={{ height: rows.length * rowHeight }}>
                {visible.map(({ row, sourceIndex }, relativeIndex) => {
                  const index = start + relativeIndex;
                  const key = rowKey(row, sourceIndex);
                  return (
                    <div
                      className={`virtual-table__row ${selectedKey === key ? "is-selected" : ""}`}
                      role="row"
                      aria-rowindex={index + 2}
                      aria-selected={selectedKey !== undefined && selectedKey !== null
                        ? selectedKey === key
                        : undefined}
                      tabIndex={onSelect ? (key === tabbableRowKey ? 0 : -1) : undefined}
                      key={key}
                      onFocus={(event) => {
                        if (event.target === event.currentTarget) setFocusedRowKey(key);
                      }}
                      onClick={(event) => {
                        if (!onSelect || isInteractiveDescendant(event.currentTarget, event.target)) return;
                        setFocusedRowKey(key);
                        onSelect(row);
                      }}
                      onKeyDown={(event) => {
                        if (!onSelect || event.target !== event.currentTarget || event.repeat) return;
                        if (event.key !== "Enter" && event.key !== " ") return;
                        event.preventDefault();
                        event.stopPropagation();
                        onSelect(row);
                      }}
                      style={{
                        gridTemplateColumns: template,
                        height: rowHeight,
                        transform: `translateY(${index * rowHeight}px)`,
                      }}
                    >
                      {columns.map((column) => (
                        <div
                          className={`virtual-table__cell ${column.align === "end" ? "is-number" : ""}`}
                          role="cell"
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
      </div>
      <div className="virtual-table__status">
        <span className="virtual-table__status-summary">
          <span>{t("table.windowRows", { count: formats.number(rows.length) })}</span>
          {activeSortColumn && sort && (
            <span className="virtual-table__window-sort" aria-live="polite">
              {t(hierarchicalSort ? "table.sortedStructure" : "table.sortedWindow", {
                column: activeSortColumn.accessibilityLabel ?? activeSortColumn.key,
                direction: t(sort.direction === "ascending"
                  ? "table.ascending"
                  : "table.descending"),
              })}
            </span>
          )}
        </span>
        <span>{t("table.domStatus", { domCount: visible.length, rowHeight })}</span>
      </div>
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

function resolveColumnWidths<T>(
  columns: VirtualColumn<T>[],
  manualWidths: Record<string, number>,
  availableWidth: number,
) {
  const items = columns.map((column) => {
    const bounds = columnBounds(column);
    const manuallySized = manualWidths[column.key] !== undefined;
    return {
      key: column.key,
      width: clamp(manualWidths[column.key] ?? bounds.initial, bounds.min, bounds.max),
      max: bounds.max,
      grow: manuallySized ? 0 : Math.max(0, column.grow ?? 0),
    };
  });
  let remaining = Math.max(
    0,
    availableWidth - items.reduce((sum, item) => sum + item.width, 0),
  );
  let candidates = items.filter((item) => item.grow > 0 && item.width < item.max);
  while (remaining > 0.5 && candidates.length > 0) {
    const totalWeight = candidates.reduce((sum, item) => sum + item.grow, 0);
    let consumed = 0;
    for (const item of candidates) {
      const share = remaining * (item.grow / totalWeight);
      const addition = Math.min(share, item.max - item.width);
      item.width += addition;
      consumed += addition;
    }
    if (consumed < 0.5) break;
    remaining -= consumed;
    candidates = candidates.filter((item) => item.width < item.max - 0.5);
  }
  const byKey = Object.fromEntries(items.map((item) => [item.key, item.width]));
  return {
    items,
    byKey,
    total: items.reduce((sum, item) => sum + item.width, 0),
  };
}

interface VirtualLinesProps {
  text: string;
  ariaLabel: string;
  height?: ViewportHeight;
  rowHeight?: number;
}

export function VirtualLines({ text, ariaLabel, height = TABLE_HEIGHT.rawLines, rowHeight = 24 }: VirtualLinesProps) {
  const lines = useMemo(() => text.split("\n"), [text]);
  const [scrollTop, setScrollTop] = useState(0);
  const viewportRef = useRef<HTMLDivElement>(null);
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
      className={`plan-code${fillsContainer ? " is-fill" : ""}`}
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
              className="plan-line"
              key={`${index}-${line}`}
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
