import { pageWindow } from "../../shared/paging";
import type { BoundedPage } from "../../types";
import { Panel } from "../primitives/Panel";
import { Pager } from "./Pager";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "./VirtualTable";
import { structureWindowRows } from "../../workbench/inspectionPaging";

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
 * would say the evidence is not there. Unlike `AccountCollection` this panel
 * states its own range in the subtitle, so a caller with no offset action still
 * shows the reader a window rather than a whole — which is why omitting
 * `onPageChange` here drops only the control, not the reading.
 */
export function PagedEvidenceTable<T>({
  title,
  ariaLabel,
  page,
  columns,
  rowKey,
  onSelect,
  emptyLabel,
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
  onPageChange?(offset: number): void | Promise<void>;
  height: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  /** Callers own the wording of the range; this module owns only the numbers. */
  formatRange(window: ReturnType<typeof pageWindow>): string;
}) {
  const window = pageWindow({
    offset: page?.offset ?? 0,
    limit: page?.limit ?? structureWindowRows(),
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
        windowControls={onPageChange && (
          <Pager
            offset={page?.offset ?? 0}
            limit={page?.limit ?? structureWindowRows()}
            total={page?.total ?? 0}
            itemCount={page?.items.length ?? 0}
            disabled={page === null}
            subject={ariaLabel}
            onPageChange={(offset) => void onPageChange(offset)}
          />
        )}
      />
    </Panel>
  );
}
