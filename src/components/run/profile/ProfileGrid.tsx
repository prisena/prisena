import {
  useCallback,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
} from "react";
import { useI18n } from "../../../i18n";
import { cx } from "../../../shared/classNames";
import { WorkbenchIcon } from "../../primitives/WorkbenchIcon";
import type { ProfileSort, ProfileSortKey } from "./profileModel";
import { revealScrollTop, rowTop, virtualGeometry, virtualRows } from "./virtualWindow";

/**
 * A window over many fixed-height rows (#655 Q4): every row stays reachable
 * by scrolling, and only the rows in view and a few around them exist. Its
 * first and last visible rows are what the window states, "a–b of N";
 * nothing is paged or capped, however many rows there are
 * (`virtualWindow.ts`). A header of `headerHeight` sticks over the rows
 * inside the same scroller.
 */
export function useVirtualWindow(count: number, rowHeight: number, headerHeight = 0, overscan = 8) {
  const [element, setElement] = useState<HTMLDivElement | null>(null);
  const [view, setView] = useState({ top: 0, height: 0 });
  useLayoutEffect(() => {
    if (!element) return undefined;
    const update = () => {
      const top = element.scrollTop;
      const height = element.clientHeight;
      setView((current) => (current.top === top && current.height === height ? current : { top, height }));
    };
    update();
    element.addEventListener("scroll", update, { passive: true });
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(update);
    observer?.observe(element);
    return () => {
      element.removeEventListener("scroll", update);
      observer?.disconnect();
    };
  }, [element]);
  // Before layout, and where nothing is laid out, two dozen rows are drawn.
  const viewport = Math.max(rowHeight, (view.height || rowHeight * 24) - headerHeight);
  const geometry = virtualGeometry(count, rowHeight, viewport);
  // A scroll offset past what fewer rows reach shows their end until the list's own reset lands.
  const rows = virtualRows(geometry, view.top, overscan);
  // `reveal` keeps its identity while the window resizes or its rows change:
  // a caller's effect that reveals its selection on `reveal` must not scroll
  // back to it whenever the Pane resizes (it reads them when called).
  const latest = useRef({ count, headerHeight, rowHeight, viewport });
  latest.current = { count, headerHeight, rowHeight, viewport };
  const reveal = useCallback((index: number) => {
    if (!element) return;
    const { count: rowCount, headerHeight: header, rowHeight: height, viewport: fallback } = latest.current;
    const visible = element.clientHeight - header;
    const next = revealScrollTop(virtualGeometry(rowCount, height, visible > 0 ? visible : fallback), element.scrollTop, index);
    if (next !== element.scrollTop) element.scrollTop = next;
  }, [element]);
  return {
    ref: setElement,
    element,
    /** The height the rows' body is laid out in. */
    bodyHeight: geometry.bodyHeight,
    /** Where row `index` is laid out in the body. */
    top: (index: number) => rowTop(geometry, view.top, index),
    start: rows.start,
    end: rows.end,
    first: rows.first,
    last: rows.last,
    pageSize: Math.max(1, Math.floor(viewport / rowHeight)),
    reveal,
  };
}

/** Where an element that scrolls both ways stands, and how much of it is seen. */
export interface ScrollView {
  readonly top: number;
  readonly left: number;
  readonly width: number;
  readonly height: number;
}

const NO_VIEW: ScrollView = Object.freeze({ top: 0, left: 0, width: 0, height: 0 });

/**
 * The scroll position and size of an element that scrolls both ways, kept as
 * it scrolls and resizes, for a window that draws only what is in view.
 * `sync` reads them at once, for a caller that has just scrolled it, so the
 * window it draws follows before the next paint.
 */
export function useScrollView() {
  const [element, setElement] = useState<HTMLDivElement | null>(null);
  const [view, setView] = useState<ScrollView>(NO_VIEW);
  const sync = useCallback(() => {
    if (!element) return;
    const next = { top: element.scrollTop, left: element.scrollLeft, width: element.clientWidth, height: element.clientHeight };
    setView((current) => (current.top === next.top && current.left === next.left
      && current.width === next.width && current.height === next.height ? current : next));
  }, [element]);
  useLayoutEffect(() => {
    if (!element) return undefined;
    sync();
    element.addEventListener("scroll", sync, { passive: true });
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(sync);
    observer?.observe(element);
    return () => {
      element.removeEventListener("scroll", sync);
      observer?.disconnect();
    };
  }, [element, sync]);
  return { ref: setElement, element, view, sync };
}

/** The next active row for a navigation key, or `null` when the key moves nothing. */
export function nextRowIndex(current: number, key: string, count: number, pageSize: number): number | null {
  if (count === 0) return null;
  const last = count - 1;
  const from = Math.max(0, Math.min(last, current));
  switch (key) {
    case "ArrowUp": return current < 0 ? 0 : Math.max(0, from - 1);
    case "ArrowDown": return current < 0 ? 0 : Math.min(last, from + 1);
    case "PageUp": return Math.max(0, from - pageSize);
    case "PageDown": return Math.min(last, from + pageSize);
    case "Home": return 0;
    case "End": return last;
    default: return null;
  }
}

export interface ProfileGridColumn {
  readonly key: string;
  readonly label: string;
  readonly align?: "end";
  /** The order its header chooses; absent, the header is not a choice. */
  readonly sort?: ProfileSortKey;
  render(row: number): ReactNode;
}

const HEADER_HEIGHT = 26;

/**
 * Profile's tables (#655 Q4, D5): a grid of fixed-height rows in its own
 * scroller — sideways too, so a narrow page never scrolls — one tab stop,
 * the arrow keys and Page Up/Down/Home/End moving the active row and Enter
 * or Space reading it, as a click does. Rows are the caller's keys: Run
 * positions of observations, or metric ids. Sorting is the caller's; a
 * sortable header states its order (`aria-sort`) and asks for the next one.
 */
export function ProfileGrid({
  ariaLabel,
  className,
  rows,
  columns,
  rowHeight = 26,
  sort = null,
  onSort,
  selected,
  onPick,
  windowLabel,
  emptyLabel,
}: {
  ariaLabel: string;
  /** Names the grid's column template. */
  className: string;
  rows: Int32Array;
  columns: readonly ProfileGridColumn[];
  rowHeight?: number;
  sort?: ProfileSort | null;
  onSort?(key: ProfileSortKey): void;
  selected: number | null;
  onPick(row: number): void;
  windowLabel(first: number, last: number, total: number): string;
  emptyLabel: string;
}) {
  const { t } = useI18n();
  const id = useId().replaceAll(":", "");
  const frame = useVirtualWindow(rows.length, rowHeight, HEADER_HEIGHT);
  const [active, setActive] = useState<number | null>(null);
  // Another list — a new search, filter or order — starts at its top, with
  // no row carried over from the one before.
  const listed = useRef(rows);
  useLayoutEffect(() => {
    if (listed.current === rows) return;
    listed.current = rows;
    setActive(null);
    if (frame.element) frame.element.scrollTop = 0;
  }, [rows, frame.element]);
  const activeKey = active ?? selected;
  const activate = (index: number) => {
    const row = rows[index];
    if (row === undefined) return;
    setActive(row);
    frame.reveal(index);
  };
  const onKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (event.target !== event.currentTarget) return;
    const current = activeKey === null ? -1 : rows.indexOf(activeKey);
    if ((event.key === "Enter" || event.key === " ") && current >= 0) {
      event.preventDefault();
      onPick(rows[current]!);
      return;
    }
    const next = nextRowIndex(current, event.key, rows.length, frame.pageSize);
    if (next === null) return;
    event.preventDefault();
    activate(next);
  };
  const visible: { row: number; index: number }[] = [];
  for (let index = frame.start; index < frame.end; index += 1) visible.push({ row: rows[index]!, index });
  const activeVisible = activeKey === null ? undefined : visible.find((item) => item.row === activeKey);
  return (
    <div className={cx("profile-grid", className)}>
      <div
        ref={frame.ref}
        className="profile-grid__scroll"
        role="grid"
        aria-label={ariaLabel}
        aria-rowcount={rows.length + 1}
        aria-colcount={columns.length}
        aria-activedescendant={activeVisible ? `${id}-row-${activeVisible.index}` : undefined}
        tabIndex={0}
        onKeyDown={onKeyDown}
      >
        <div className="profile-grid__content">
          <div className="profile-grid__row profile-grid__row--head" role="row" aria-rowindex={1}>
            {columns.map((column) => {
              const current = column.sort !== undefined && sort?.key === column.sort ? sort : null;
              return (
                <div
                  key={column.key}
                  className={cx("profile-grid__cell", column.align === "end" && "is-end")}
                  role="columnheader"
                  aria-sort={column.sort === undefined ? undefined
                    : current === null ? "none" : current.descending ? "descending" : "ascending"}
                >
                  {column.sort !== undefined && onSort ? (
                    <button
                      type="button"
                      className={cx("profile-grid__sort", current !== null && "is-active")}
                      aria-label={t("profile.sortBy", { column: column.label })}
                      onClick={() => onSort(column.sort!)}
                    >
                      <span>{column.label}</span>
                      <WorkbenchIcon name={current === null ? "sortable" : current.descending ? "arrowDown" : "arrowUp"} />
                    </button>
                  ) : <span>{column.label}</span>}
                </div>
              );
            })}
          </div>
          {rows.length === 0 ? (
            <p className="profile-grid__empty" role="row"><span role="gridcell">{emptyLabel}</span></p>
          ) : (
            <div className="profile-grid__body" style={{ height: frame.bodyHeight }}>
              {visible.map(({ row, index }) => (
                <div
                  key={row}
                  id={`${id}-row-${index}`}
                  className={cx(
                    "profile-grid__row",
                    row === selected && "is-selected",
                    row === activeKey && "is-active",
                  )}
                  role="row"
                  aria-rowindex={index + 2}
                  aria-selected={row === selected}
                  style={{ height: rowHeight, transform: `translateY(${frame.top(index)}px)` }}
                  onClick={() => {
                    setActive(row);
                    onPick(row);
                  }}
                >
                  {columns.map((column) => (
                    <div key={column.key} className={cx("profile-grid__cell", column.align === "end" && "is-end")} role="gridcell">
                      {column.render(row)}
                    </div>
                  ))}
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
      <div className="profile-grid__foot">{windowLabel(frame.first, frame.last, rows.length)}</div>
    </div>
  );
}
