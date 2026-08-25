import { pageWindow } from "../../shared/paging";
import type { BoundedPage } from "../../types";
import { useAccountCardFocused } from "../primitives/AccountCard";
import type { AccountCoverage } from "../primitives/accountEvidence";
import { Pager } from "./Pager";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "./VirtualTable";

/**
 * A bounded sequence inside an account card (ADR-0075).
 *
 * This is `PagedEvidenceTable` with its frame removed: the card header already
 * names the collection and states the window as coverage, so the Panel and its
 * range subtitle would print the same reading twice. What stays is the part
 * that carries meaning — a virtualised table and a real Pager, because a
 * window the reader cannot move is not a window.
 *
 * Height is decided here rather than by a per-route oracle. In a grid cell the
 * table gets a whole number of rows so it never shows a sliced one; given the
 * page by focus, it fills the track it now definitely has.
 */
const GRID_CELL_ROWS = 6;
const ROW_HEIGHT = 32;

export function AccountCollection<T>({
  ariaLabel,
  page,
  columns,
  rowKey,
  onSelect,
  emptyLabel,
  previousLabel,
  nextLabel,
  onPageChange,
  scrollTop,
  onScrollTopChange,
  height,
}: {
  ariaLabel: string;
  page: BoundedPage<T> | null;
  columns: VirtualColumn<T>[];
  rowKey(item: T): string | number;
  onSelect?(item: T): void | Promise<void>;
  emptyLabel: string;
  previousLabel: string;
  nextLabel: string;
  onPageChange?(offset: number): void | Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  /** Overrides the focus-derived height. Rarely right; prefer the default. */
  height?: ViewportHeight;
}) {
  const focused = useAccountCardFocused();
  const resolvedHeight: ViewportHeight = height
    ?? (focused ? "fill" : GRID_CELL_ROWS * ROW_HEIGHT);

  return (
    <div className="account-collection">
      <VirtualTable
        ariaLabel={ariaLabel}
        columns={columns}
        rows={page?.items ?? []}
        rowKey={rowKey}
        onSelect={onSelect ? (item) => void onSelect(item) : undefined}
        emptyLabel={emptyLabel}
        height={resolvedHeight}
        rowHeight={ROW_HEIGHT}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
      <div className="account-collection__pager">
        <Pager
          offset={page?.offset ?? 0}
          limit={page?.limit ?? 100}
          total={page?.total ?? 0}
          itemCount={page?.items.length ?? 0}
          disabled={page === null || !onPageChange}
          previousLabel={previousLabel}
          nextLabel={nextLabel}
          onPageChange={(offset) => void onPageChange?.(offset)}
        />
      </div>
    </div>
  );
}

/**
 * The coverage a bounded page declares.
 *
 * A page that has not arrived is `pending` rather than an empty window: "0 of
 * 0" would state that the sequence is empty, which is a reading the evidence
 * has not made yet. A window that holds everything is `complete`, because
 * calling it a window would imply there is more to move to.
 *
 * `empty` is required, and that is the point. A sequence with no items is the
 * one case this function cannot answer — only the caller knows whether the
 * subject has no such account (`notApplicable`), whether a bound was hit
 * (`notRetained`), or whether the source was silent (`unavailable`). Returning
 * `complete · 0` instead would be the exact lie the grammar exists to prevent:
 * a bound that was hit is not a collection of size zero. Callers must also
 * render no body in that case, since an empty table restates the zero.
 */
export function pageCoverage(
  page: BoundedPage<unknown> | null,
  empty: AccountCoverage,
): AccountCoverage {
  if (!page) return { kind: "pending" };
  if (page.total === 0 || page.items.length === 0) return empty;
  if (page.offset === 0 && page.items.length >= page.total) {
    return { kind: "complete", retained: page.total };
  }
  return { kind: "window", offset: page.offset, limit: page.limit, total: page.total };
}

/**
 * Whether a page has rows to render. Pairs with `pageCoverage`: when this is
 * false the card states its `empty` reason and passes no children.
 */
export function pageHasRows(page: BoundedPage<unknown> | null): boolean {
  return Boolean(page && page.items.length > 0);
}

/**
 * The coverage of a listing narrowed from a wider retained window.
 *
 * Filtering a window never produces a complete account of anything: the parts
 * that matched are only the parts that were in hand. This keeps the derived
 * listing bounded by the source window's own total so a narrowed slice cannot
 * present itself as the whole.
 */
export function derivedCoverage(
  source: BoundedPage<unknown> | null,
  derivedCount: number,
  empty: AccountCoverage,
): AccountCoverage {
  if (!source) return { kind: "pending" };
  if (derivedCount === 0) return empty;
  const sourceComplete = source.offset === 0 && source.items.length >= source.total;
  return sourceComplete
    ? { kind: "complete", retained: derivedCount }
    : { kind: "window", offset: 0, limit: derivedCount, total: source.total };
}

/** The window's own reading, for callers that also want it in words. */
export function collectionRange(page: BoundedPage<unknown> | null) {
  return pageWindow({
    offset: page?.offset ?? 0,
    limit: page?.limit ?? 100,
    total: page?.total ?? 0,
    itemCount: page?.items.length ?? 0,
  });
}

/** Reads the shared table row height, for callers sizing their own bodies. */
export function accountRowHeight(): number {
  return ROW_HEIGHT;
}

export { GRID_CELL_ROWS };
