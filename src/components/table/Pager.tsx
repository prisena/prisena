import { pageWindow } from "../../shared/paging";

export function Pager({
  offset,
  limit,
  total,
  itemCount,
  nextOffset,
  disabled = false,
  previousLabel,
  nextLabel,
  rangeLabel,
  onPageChange,
}: {
  offset: number;
  limit: number;
  total: number;
  itemCount: number;
  nextOffset?: number;
  disabled?: boolean;
  previousLabel: string;
  nextLabel: string;
  rangeLabel?: string;
  onPageChange(offset: number): void;
}) {
  const window = pageWindow({ offset, limit, total, itemCount, nextOffset });
  return (
    <div className="pager">
      <button
        type="button"
        aria-label={previousLabel}
        disabled={disabled || !window.hasPrevious}
        onClick={() => onPageChange(window.previousOffset)}
      >
        ‹
      </button>
      <span>{rangeLabel ?? `${window.page} / ${window.pageCount}`}</span>
      <button
        type="button"
        aria-label={nextLabel}
        disabled={disabled || !window.hasNext}
        onClick={() => onPageChange(window.nextOffset)}
      >
        ›
      </button>
    </div>
  );
}
