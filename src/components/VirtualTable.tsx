import { useMemo, useState, type ReactNode } from "react";
import { useI18n } from "../i18n";

export interface VirtualColumn<T> {
  key: string;
  label: ReactNode;
  width: string;
  align?: "start" | "end";
  render(item: T, index: number): ReactNode;
}

interface VirtualTableProps<T> {
  columns: VirtualColumn<T>[];
  rows: T[];
  rowKey(item: T, index: number): string | number;
  height?: number;
  rowHeight?: number;
  selectedKey?: string | number | null;
  onSelect?(item: T): void;
  emptyLabel?: string;
  ariaLabel: string;
}

export function VirtualTable<T>({
  columns,
  rows,
  rowKey,
  height = 308,
  rowHeight = 32,
  selectedKey,
  onSelect,
  emptyLabel,
  ariaLabel,
}: VirtualTableProps<T>) {
  const { formats, t } = useI18n();
  const [scrollTop, setScrollTop] = useState(0);
  const overscan = 7;
  const start = Math.max(0, Math.floor(scrollTop / rowHeight) - overscan);
  const visibleCount = Math.ceil(height / rowHeight) + overscan * 2;
  const end = Math.min(rows.length, start + visibleCount);
  const visible = useMemo(() => rows.slice(start, end), [rows, start, end]);
  const template = columns.map((column) => column.width).join(" ");

  return (
    <div className="virtual-table" role="table" aria-label={ariaLabel}>
      <div className="virtual-table__horizontal">
        <div className="virtual-table__content" style={{ minWidth: minTableWidth(columns) }}>
          <div className="virtual-table__header" role="row" style={{ gridTemplateColumns: template }}>
            {columns.map((column) => (
              <div
                className={`virtual-table__cell virtual-table__cell--header ${column.align === "end" ? "is-number" : ""}`}
                role="columnheader"
                key={column.key}
              >
                {column.label}
              </div>
            ))}
          </div>
          <div
            className="virtual-table__viewport"
            style={{ height }}
            onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)}
          >
            {rows.length === 0 ? (
              <div className="empty-table">{emptyLabel ?? t("table.noRows")}</div>
            ) : (
              <div className="virtual-table__spacer" style={{ height: rows.length * rowHeight }}>
                {visible.map((row, relativeIndex) => {
                  const index = start + relativeIndex;
                  const key = rowKey(row, index);
                  return (
                    <div
                      className={`virtual-table__row ${selectedKey === key ? "is-selected" : ""}`}
                      role="row"
                      aria-rowindex={index + 2}
                      key={key}
                      onClick={() => onSelect?.(row)}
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
                          {column.render(row, index)}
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
        <span>{t("table.windowRows", { count: formats.number(rows.length) })}</span>
        <span>{t("table.domStatus", { domCount: visible.length, rowHeight })}</span>
      </div>
    </div>
  );
}

function minTableWidth<T>(columns: VirtualColumn<T>[]) {
  return columns.reduce((sum, column) => {
    const parsed = Number.parseInt(column.width, 10);
    return sum + (Number.isFinite(parsed) ? parsed : 140);
  }, 0);
}

interface VirtualLinesProps {
  text: string;
  height?: number;
  rowHeight?: number;
}

export function VirtualLines({ text, height = 310, rowHeight = 24 }: VirtualLinesProps) {
  const lines = useMemo(() => text.split("\n"), [text]);
  const [scrollTop, setScrollTop] = useState(0);
  const start = Math.max(0, Math.floor(scrollTop / rowHeight) - 8);
  const end = Math.min(lines.length, start + Math.ceil(height / rowHeight) + 16);

  return (
    <div
      className="plan-code"
      style={{ height }}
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
