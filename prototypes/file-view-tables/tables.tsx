// PROTOTYPE / THROWAWAY. Three table designs over one recorded table block.
// Every cell is the production value renderer (`DocumentValueView`) of the
// Worker's own value, so marks, links, ratios and absent reasons are real;
// only the table around them differs. Each card is the production
// `AccountCard` with the block's own title, coverage and provenance.
import { useMemo, useState, type ReactNode } from "react";
import { blockProvenance, documentBlockVisual } from "../../src/components/document/DocumentRenderer";
import type { DocumentLinkOpener } from "../../src/components/document/documentValues";
import { DocumentValueView, documentValueSortKey } from "../../src/components/document/documentValues";
import { AccountCard } from "../../src/components/primitives/AccountCard";
import type { AccountCoverage } from "../../src/components/primitives/accountEvidence";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { useI18n } from "../../src/i18n";
import { cx } from "../../src/shared/classNames";
import type { DocumentValue } from "../../src/types";
import { alignsEnd, columnAt, designOf, type CompoundColumn, type TableBlock } from "./tableConfig";

export type TableDesignVariant = "quiet" | "essentials" | "compound";

interface Row { readonly index: number; readonly cells: readonly DocumentValue[] }
interface Sort { readonly column: number; readonly descending: boolean }

function compare(a: DocumentValue | undefined, b: DocumentValue | undefined): number {
  const left = a === undefined ? null : documentValueSortKey(a);
  const right = b === undefined ? null : documentValueSortKey(b);
  if (left === right) return 0;
  if (left === null) return 1;
  if (right === null) return -1;
  return left < right ? -1 : 1;
}

function useSortedRows(block: TableBlock, sort: Sort | null): Row[] {
  return useMemo(() => {
    const rows = block.rows.map((cells, index) => ({ index, cells }));
    if (sort === null) return rows;
    const sorted = [...rows].sort((a, b) => compare(a.cells[sort.column], b.cells[sort.column]));
    return sort.descending ? sorted.reverse() : sorted;
  }, [block.rows, sort]);
}

function nextSort(current: Sort | null, column: number): Sort | null {
  if (current === null || current.column !== column) return { column, descending: false };
  return current.descending ? null : { column, descending: true };
}

function SortableHead({ label, column, sort, onSort, end, className }: {
  label: string;
  column: number;
  sort: Sort | null;
  onSort(column: number): void;
  end?: boolean;
  className?: string;
}) {
  const active = sort !== null && sort.column === column;
  return (
    <th scope="col" className={cx(end && "is-end", className)} aria-sort={active ? (sort!.descending ? "descending" : "ascending") : undefined}>
      <button type="button" className="fvt-sort" onClick={() => onSort(column)}>
        <span>{label}</span>
        <span className={cx("fvt-sort__mark", active && "is-active")} aria-hidden="true">
          {active ? (sort!.descending ? "↓" : "↑") : "↕"}
        </span>
      </button>
    </th>
  );
}

// ---------------------------------------------------------------------------
// B · Quiet table: every column, calmer.
// ---------------------------------------------------------------------------

function QuietTable({ block, openLink }: { block: TableBlock; openLink: DocumentLinkOpener }) {
  const [sort, setSort] = useState<Sort | null>(null);
  const rows = useSortedRows(block, sort);
  return (
    <div className="fvt-scroll">
      <table className="fvt-table is-quiet">
        <thead>
          <tr>
            {block.columns.map((column, position) => (
              <SortableHead key={column.id} label={column.label} column={position} sort={sort}
                onSort={(next) => setSort((current) => nextSort(current, next))}
                end={alignsEnd(column.kind)} className={position === 0 ? "is-sticky" : undefined} />
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.index} data-table-row="">
              {block.columns.map((column, position) => (
                <td key={column.id} className={cx(alignsEnd(column.kind) && "is-end", position === 0 && "is-sticky")}>
                  <div className="fvt-cell"><DocumentValueView value={row.cells[position]!} openLink={openLink} /></div>
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

// ---------------------------------------------------------------------------
// C · Essentials and row details.
// ---------------------------------------------------------------------------

function EssentialsTable({ block, openLink }: { block: TableBlock; openLink: DocumentLinkOpener }) {
  const design = designOf(block);
  const [visible, setVisible] = useState<ReadonlySet<number>>(() => new Set(
    design.lead.map((label) => columnAt(block, label)).filter((index) => index >= 0),
  ));
  const [open, setOpen] = useState<ReadonlySet<number>>(() => new Set());
  const [choosing, setChoosing] = useState(false);
  const [sort, setSort] = useState<Sort | null>(null);
  const rows = useSortedRows(block, sort);
  const shown = block.columns.map((column, position) => ({ column, position })).filter(({ position }) => visible.has(position));
  const hidden = block.columns.map((column, position) => ({ column, position })).filter(({ position }) => !visible.has(position));
  const allOpen = rows.length > 0 && rows.every((row) => open.has(row.index));
  const toggleRow = (index: number) => setOpen((current) => {
    const next = new Set(current);
    if (next.has(index)) next.delete(index); else next.add(index);
    return next;
  });
  return (
    <>
      <div className="fvt-toolbar">
        <button type="button" className="fvt-toolbar__button" aria-expanded={choosing} onClick={() => setChoosing((value) => !value)}>
          <WorkbenchIcon name="columns" />
          <span>{shown.length} of {block.columns.length} columns</span>
        </button>
        {hidden.length > 0 && (
          <button type="button" className="fvt-toolbar__button" onClick={() => setOpen(allOpen ? new Set() : new Set(rows.map((row) => row.index)))}>
            <span>{allOpen ? "Collapse all details" : "Expand all details"}</span>
          </button>
        )}
        {choosing && (
          <div className="fvt-chooser" role="group" aria-label="Columns">
            {block.columns.map((column, position) => (
              <label key={column.id} className={cx("fvt-chip", visible.has(position) && "is-on")}>
                <input type="checkbox" checked={visible.has(position)} onChange={() => setVisible((current) => {
                  const next = new Set(current);
                  if (next.has(position)) { if (next.size > 1) next.delete(position); } else next.add(position);
                  return next;
                })} />
                <span>{column.label}</span>
              </label>
            ))}
          </div>
        )}
      </div>
      <div className="fvt-scroll">
        <table className="fvt-table is-quiet is-essentials">
          <thead>
            <tr>
              <th className="fvt-disclosure-cell" aria-label="Details" />
              {shown.map(({ column, position }) => (
                <SortableHead key={column.id} label={column.label} column={position} sort={sort}
                  onSort={(next) => setSort((current) => nextSort(current, next))} end={alignsEnd(column.kind)} />
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => {
              const isOpen = open.has(row.index);
              return [
                <tr key={`${row.index}`} data-table-row="" className={cx(isOpen && "is-open")}>
                  <td className="fvt-disclosure-cell">
                    {hidden.length > 0 && (
                      <button type="button" className="fvt-disclosure" aria-expanded={isOpen} aria-label={isOpen ? "Hide details" : "Show details"}
                        onClick={() => toggleRow(row.index)}>
                        <span className={isOpen ? "is-expanded" : ""}><WorkbenchIcon name="chevron" /></span>
                      </button>
                    )}
                  </td>
                  {shown.map(({ column, position }) => (
                    <td key={column.id} className={cx(alignsEnd(column.kind) && "is-end")}>
                      <div className="fvt-cell"><DocumentValueView value={row.cells[position]!} openLink={openLink} /></div>
                    </td>
                  ))}
                </tr>,
                isOpen && hidden.length > 0 ? (
                  <tr key={`${row.index}:details`} className="fvt-details">
                    <td />
                    <td colSpan={shown.length}>
                      <dl className="fvt-pairs">
                        {hidden.map(({ column, position }) => (
                          <div key={column.id} className="fvt-pair">
                            <dt>{column.label}</dt>
                            <dd><DocumentValueView value={row.cells[position]!} openLink={openLink} /></dd>
                          </div>
                        ))}
                      </dl>
                    </td>
                  </tr>
                ) : null,
              ];
            })}
          </tbody>
        </table>
      </div>
    </>
  );
}

// ---------------------------------------------------------------------------
// D · Compound rows: related fields share a two-line cell.
// ---------------------------------------------------------------------------

function CompoundCell({ block, compound, row, openLink }: {
  block: TableBlock;
  compound: CompoundColumn;
  row: Row;
  openLink: DocumentLinkOpener;
}) {
  const primaryAt = columnAt(block, compound.primary);
  const primary = primaryAt < 0 ? undefined : row.cells[primaryAt];
  const parts: ReactNode[] = [];
  for (const part of compound.secondary ?? []) {
    const at = columnAt(block, part.column);
    const value = at < 0 ? undefined : row.cells[at];
    if (value === undefined) continue;
    // An absent value states its reason alone; the words around it would read as a value.
    const words = value.kind === "absent";
    parts.push(
      <span key={part.column} className="fvt-part">
        {!words && part.prefix && <span className="fvt-part__word">{part.prefix}</span>}
        <DocumentValueView value={value} openLink={openLink} />
        {!words && part.suffix && <span className="fvt-part__word">{part.suffix}</span>}
      </span>,
    );
  }
  return (
    <td className={cx(compound.align === "end" && "is-end")}>
      <div className="fvt-primary">
        {compound.primaryPrefix && primary?.kind !== "absent" && <span className="fvt-part__word">{compound.primaryPrefix}</span>}
        {primary === undefined ? null : <DocumentValueView value={primary} openLink={openLink} />}
      </div>
      {parts.length > 0 && <div className="fvt-secondary">{parts}</div>}
    </td>
  );
}

function CompoundTable({ block, openLink }: { block: TableBlock; openLink: DocumentLinkOpener }) {
  const design = designOf(block);
  const [sort, setSort] = useState<Sort | null>(null);
  const rows = useSortedRows(block, sort);
  return (
    <div className="fvt-scroll">
      <table className="fvt-table is-quiet is-compound">
        <thead>
          <tr>
            {design.compound.map((compound) => (
              <SortableHead key={compound.title} label={compound.title} column={columnAt(block, compound.primary)} sort={sort}
                onSort={(next) => setSort((current) => nextSort(current, next))} end={compound.align === "end"} />
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.index} data-table-row="">
              {design.compound.map((compound) => (
                <CompoundCell key={compound.title} block={block} compound={compound} row={row} openLink={openLink} />
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

// ---------------------------------------------------------------------------
// The account card around any of them.
// ---------------------------------------------------------------------------

export function PrototypeTableCard({ variant, block, openLink, blockKey }: {
  variant: TableDesignVariant;
  block: TableBlock;
  openLink: DocumentLinkOpener;
  blockKey: string;
}) {
  const { t } = useI18n();
  const visual = documentBlockVisual(block, "parquet");
  const title = block.title ?? t("document.blockTable");
  const offset = block.offset ?? 0;
  const shown = block.rows.length;
  const total = block.total ?? offset + shown;
  const coverage: AccountCoverage = offset > 0 || total > shown
    ? { kind: "window", offset, limit: Math.max(shown, 1), total }
    : { kind: "complete", retained: shown };
  return (
    <AccountCard id={`prototype-table-${blockKey}`} icon={visual.icon} tone={visual.tone} title={title}
      bodyKind="collection" coverage={coverage} provenance={blockProvenance(block, "decoderNative")} wide
      className={`fvt-card is-${variant}`}>
      {variant === "quiet" && <QuietTable block={block} openLink={openLink} />}
      {variant === "essentials" && <EssentialsTable block={block} openLink={openLink} />}
      {variant === "compound" && <CompoundTable block={block} openLink={openLink} />}
    </AccountCard>
  );
}
