import { pageWindow } from "../../shared/paging";
import type { BoundedPage } from "../../types";
import { Panel } from "../primitives/Panel";
import { Pager } from "./Pager";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "./VirtualTable";

/**
 * One bounded page of evidence, framed and paged.
 *
 * Every structure route shows the same thing — a window over a sequence the
 * reader is not allowed to load in full — and each format had rebuilt the frame
 * around it: a panel whose subtitle says which slice is on screen, a pager in
 * the panel's actions, a virtualised table underneath. Rebuilt identically, so
 * the arrangement was never a format's decision; it was a decision about how a
 * bounded reading is presented, made once per format by accident.
 *
 * `page` is nullable because a route renders before its page arrives, and the
 * frame has to stand while it does: reading a "0 of 0" range and then watching
 * it settle tells the reader the window is still opening, where an absent panel
 * would say the evidence is not there. `onPageChange` is optional for the same
 * honesty in the other direction — a caller holding a page it cannot advance
 * still shows the pager, greyed, so the range on screen reads as a window
 * rather than as the whole.
 */
export function PagedEvidenceTable<T>({
  title,
  ariaLabel,
  page,
  columns,
  rowKey,
  onSelect,
  emptyLabel,
  previousLabel,
  nextLabel,
  onPageChange,
  height,
  scrollTop,
  onScrollTopChange,
  formatRange,
}: {
  title: string;
  ariaLabel: string;
  page: BoundedPage<T> | null;
  columns: VirtualColumn<T>[];
  rowKey(item: T): string | number;
  onSelect?(item: T): void | Promise<void>;
  emptyLabel: string;
  previousLabel: string;
  nextLabel: string;
  onPageChange?(offset: number): void | Promise<void>;
  height: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  /** Callers own the wording of the range; this module owns only the numbers. */
  formatRange(window: ReturnType<typeof pageWindow>): string;
}) {
  const window = pageWindow({
    offset: page?.offset ?? 0,
    limit: page?.limit ?? 100,
    total: page?.total ?? 0,
    itemCount: page?.items.length ?? 0,
  });
  return (
    <Panel
      title={title}
      subtitle={formatRange(window)}
      flush
      surface="metadata"
      className={height === "fill" ? "adaptive-data-panel" : ""}
      actions={(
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
      )}
    >
      <VirtualTable
        ariaLabel={ariaLabel}
        columns={columns}
        rows={page?.items ?? []}
        rowKey={rowKey}
        onSelect={onSelect ? (item) => void onSelect(item) : undefined}
        emptyLabel={emptyLabel}
        height={height}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    </Panel>
  );
}
