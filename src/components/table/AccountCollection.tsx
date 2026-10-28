import type { BoundedPage } from "../../types";
import {
  useAccountCardOwnsPage,
  useAccountCardRendersWholeWindow,
} from "../primitives/AccountCard";
import {
  coverageDeclaredItems,
  type AccountCoverage,
} from "../primitives/accountEvidence";
import { Pager } from "./Pager";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "./VirtualTable";
import { evidenceWindowRows } from "../../evidenceWindow";

/**
 * A bounded sequence inside an account card (ADR-0075).
 *
 * The card header already names the collection and states the window as
 * coverage, so this draws no frame of its own that would print the same
 * reading twice. What stays is the part that carries meaning — a virtualised
 * table and a real Pager, wherever there is a window to move. A collection that holds its whole sequence draws no
 * control at all: the header's `complete · 3` already says so, and a stepper
 * whose only destination is where the reader already stands is a promise the
 * page cannot keep (ADR-0079).
 *
 * Height is decided here rather than by a per-route oracle. In a grid cell the
 * table gets a whole number of rows so it never shows a sliced one, and pages
 * through the rest; on a page that holds nothing else it fills the track it
 * now definitely has.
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
  onPageChange,
  busy = false,
  scrollTop,
  onScrollTopChange,
  height,
  rowHeight = ROW_HEIGHT,
  frozenColumns,
}: {
  ariaLabel: string;
  page: BoundedPage<T> | null;
  columns: VirtualColumn<T>[];
  rowKey(item: T): string | number;
  onSelect?(item: T): void | Promise<void>;
  emptyLabel: string;
  /**
   * Omitted when no typed action can move this window. That is not the same
   * as `disabled`, which is a read in flight: one says "not yet", the other
   * says "there is no such action", and a greyed-out Pager says the first
   * about the second. The card header already states `window 0–49 of 320` and
   * the cut line counts what is missing.
   */
  onPageChange?(offset: number): void | Promise<void>;
  /**
   * A read for this collection is in flight. The Pager stays and greys, which
   * is the "not yet" that omitting `onPageChange` must not be made to say — a
   * control that disappears while a page loads and returns when it lands reads
   * as the product losing the ability, not as one busy moment. The collection
   * itself is marked busy, so a caller needs no wrapper to say it.
   */
  busy?: boolean;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  /** Overrides the derived height. Rarely right; prefer the default. */
  height?: ViewportHeight;
  /**
   * One row's fixed height. Every row of one table is the same, so the
   * viewport stays a whole number of them.
   */
  rowHeight?: number;
  /** Leading columns that stay in view while the table scrolls sideways. */
  frozenColumns?: number;
}) {
  const ownsPage = useAccountCardOwnsPage();
  const wholeWindow = useAccountCardRendersWholeWindow();
  // The page's most-detailed account renders its window whole. It is the last
  // thing on the page, so a tall card pushes nothing out of reach — the page
  // scrolls, and the reader keeps the gesture that brought them down to it
  // instead of swapping to a second scroller nested inside a 192px viewport.
  //
  // Bounded by the window, not by the sequence: the rows are one page of a read
  // whose length the Evidence window setting fixes, so this cannot grow without
  // limit however large the total is.
  //
  // A window shorter than the grid cell's rows is drawn at its own length: a
  // one-row listing in a six-row viewport was five rows of empty table under
  // a header, the frame declaring more than the card holds.
  const rows = Math.max(1, page?.items.length ?? 0);
  const resolvedHeight: ViewportHeight = height
    ?? (wholeWindow
      ? rows * rowHeight
      : ownsPage ? "fill" : Math.min(GRID_CELL_ROWS, rows) * rowHeight);

  return (
    <div className="account-collection" aria-busy={busy || undefined}>
      <VirtualTable
        ariaLabel={ariaLabel}
        columns={columns}
        rows={page?.items ?? []}
        rowKey={rowKey}
        onSelect={onSelect ? (item) => void onSelect(item) : undefined}
        emptyLabel={emptyLabel}
        height={resolvedHeight}
        rowHeight={rowHeight}
        frozenColumns={frozenColumns}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
        windowControls={onPageChange && (
          <Pager
            offset={page?.offset ?? 0}
            limit={page?.limit ?? evidenceWindowRows()}
            total={page?.total ?? 0}
            itemCount={page?.items.length ?? 0}
            disabled={busy || page === null}
            subject={ariaLabel}
            onPageChange={(offset) => void onPageChange(offset)}
          />
        )}
      />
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
 * How many rows a collection card's coverage declares that its body will not
 * render.
 *
 * A window is exactly where the two can disagree: the header states `limit`
 * rows between `offset` and `total` while the Session retained whatever the
 * read actually returned. When a read comes back short the card would otherwise
 * declare rows its table does not hold, which is the header lying about its own
 * body — so the difference is counted on screen instead (ADR-0075).
 *
 * Shared rather than per-format because the table's own foot used to state the
 * arrived count beside every chip, and five cards were quietly relying on that
 * to cover a `cut` they never passed. Now that the chip is the one reading of
 * the window, the shortfall has to be stated where the law says it belongs.
 * Pairs with `pageCoverage`.
 */
export function collectionCut(
  coverage: AccountCoverage,
  page: BoundedPage<unknown> | null,
): { hidden: number } | undefined {
  const declared = coverageDeclaredItems(coverage);
  if (declared === null || !page) return undefined;
  const hidden = declared - page.items.length;
  return hidden > 0 ? { hidden } : undefined;
}

/** Reads the shared table row height, for callers sizing their own bodies. */
export function accountRowHeight(): number {
  return ROW_HEIGHT;
}

export { GRID_CELL_ROWS };
