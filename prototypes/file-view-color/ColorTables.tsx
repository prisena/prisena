// PROTOTYPE / THROWAWAY. Round three's Compound rows with colour. Four
// treatments over the same two-line cells:
//
// - none:   round three as chosen, for reference.
// - levels: the structural level's tone (Row Group, Column Chunk, Page) on
//           the row's identity, and the stored size as a bar in that tone
//           against the table's largest.
// - heat:   the stored size tinted by the Quick Look's own ramp, read against
//           the table's even share, so a colour means the same skew as in the
//           picture above the table.
// - bands:  the level's tone as alternating row bands instead of rules.
//
// Every cell is still the production value renderer of the Worker's value.
import { useEffect, useMemo, useState, type CSSProperties, type ReactNode } from "react";
import { blockProvenance, documentBlockVisual } from "../../src/components/document/DocumentRenderer";
import { DocumentValueView, documentValueSortKey, type DocumentLinkOpener } from "../../src/components/document/documentValues";
import { AccountCard } from "../../src/components/primitives/AccountCard";
import type { AccountCoverage } from "../../src/components/primitives/accountEvidence";
import {
  buildQuickLookLut,
  fillAt,
  lutGradient,
  readQuickLookRamp,
  sharePosition,
  type QuickLookFill,
} from "../../src/components/quicklook/quickLookModel";
import { useI18n } from "../../src/i18n";
import { cx } from "../../src/shared/classNames";
import { useTheme } from "../../src/theme";
import type { DocumentColumnTone, DocumentValue } from "../../src/types";
import { columnAt, designOf, type CompoundColumn, type TableBlock } from "../file-view-tables/tableConfig";

export type TableColor = "none" | "levels" | "heat" | "bands";

const TONE: Readonly<Record<DocumentColumnTone, string | null>> = {
  rowGroup: "var(--level-row-group)",
  columnChunk: "var(--level-column-chunk)",
  page: "var(--level-page)",
  metadata: null,
  encoded: null,
  derived: null,
};

/** The structural level a table lists, from the first column that states one. */
function levelTone(block: TableBlock): string {
  for (const column of block.columns) {
    const tone = column.tone === undefined ? null : TONE[column.tone];
    if (tone !== null) return tone;
  }
  return "var(--level-file)";
}

interface Row { readonly index: number; readonly cells: readonly DocumentValue[] }
interface Sort { readonly column: number; readonly descending: boolean }

function magnitude(value: DocumentValue | undefined): number | null {
  return value !== undefined && (value.kind === "bytes" || value.kind === "number") ? value.value : null;
}

/** The stored size each row states, and the table's largest and even share of it. */
function storedStats(block: TableBlock, compounds: readonly CompoundColumn[]) {
  const stored = compounds.find((compound) => compound.title === "Stored");
  if (stored === undefined) return null;
  const at = columnAt(block, stored.primary);
  const known = block.rows.map((row) => magnitude(row[at])).filter((value): value is number => value !== null && value > 0);
  if (known.length === 0) return null;
  return {
    title: stored.title,
    max: Math.max(...known),
    even: known.reduce((sum, value) => sum + value, 0) / known.length,
    at,
  };
}

/** The Quick Look ramp as the current theme draws it, rebuilt after a theme change lands. */
function useQuickLookLut(): readonly QuickLookFill[] {
  const { resolvedMode } = useTheme();
  const [lut, setLut] = useState<readonly QuickLookFill[]>(() => buildQuickLookLut(readQuickLookRamp()));
  useEffect(() => {
    const frame = requestAnimationFrame(() => setLut(buildQuickLookLut(readQuickLookRamp())));
    return () => cancelAnimationFrame(frame);
  }, [resolvedMode]);
  return lut;
}

function compare(a: DocumentValue | undefined, b: DocumentValue | undefined): number {
  const left = a === undefined ? null : documentValueSortKey(a);
  const right = b === undefined ? null : documentValueSortKey(b);
  if (left === right) return 0;
  if (left === null) return 1;
  if (right === null) return -1;
  return left < right ? -1 : 1;
}

function Parts({ block, compound, row, openLink }: {
  block: TableBlock;
  compound: CompoundColumn;
  row: Row;
  openLink: DocumentLinkOpener;
}) {
  const parts: ReactNode[] = [];
  for (const part of compound.secondary ?? []) {
    const at = columnAt(block, part.column);
    const value = at < 0 ? undefined : row.cells[at];
    if (value === undefined) continue;
    const words = value.kind === "absent";
    parts.push(
      <span key={part.column} className="fvt-part">
        {!words && part.prefix && <span className="fvt-part__word">{part.prefix}</span>}
        <DocumentValueView value={value} openLink={openLink} />
        {!words && part.suffix && <span className="fvt-part__word">{part.suffix}</span>}
      </span>,
    );
  }
  return parts.length === 0 ? null : <div className="fvt-secondary">{parts}</div>;
}

export function ColorTableCard({ color, block, openLink, blockKey }: {
  color: TableColor;
  block: TableBlock;
  openLink: DocumentLinkOpener;
  blockKey: string;
}) {
  const { t } = useI18n();
  const design = designOf(block);
  const [sort, setSort] = useState<Sort | null>(null);
  const lut = useQuickLookLut();
  const stats = useMemo(() => storedStats(block, design.compound), [block, design.compound]);
  const rows = useMemo((): Row[] => {
    const indexed = block.rows.map((cells, index) => ({ index, cells }));
    if (sort === null) return indexed;
    const sorted = [...indexed].sort((a, b) => compare(a.cells[sort.column], b.cells[sort.column]));
    return sort.descending ? sorted.reverse() : sorted;
  }, [block.rows, sort]);
  const visual = documentBlockVisual(block, "parquet");
  const title = block.title ?? t("document.blockTable");
  const offset = block.offset ?? 0;
  const shown = block.rows.length;
  const total = block.total ?? offset + shown;
  const coverage: AccountCoverage = offset > 0 || total > shown
    ? { kind: "window", offset, limit: Math.max(shown, 1), total }
    : { kind: "complete", retained: shown };
  const tone = levelTone(block);

  return (
    <AccountCard id={`prototype-color-table-${blockKey}`} icon={visual.icon} tone={visual.tone} title={title}
      bodyKind="collection" coverage={coverage} provenance={blockProvenance(block, "decoderNative")} wide
      className={`fvt-card fvc-card is-${color}`}>
      {color === "heat" && stats !== null && (
        <div className="fvc-legend" aria-label="Stored colour: this row's share against the table's even share, on the Quick Look ramp">
          <span>Stored against the table's even share</span>
          <span className="fvc-legend__ramp" style={{ background: lutGradient([...lut]) }} aria-hidden="true" />
          <span className="fvc-legend__ends"><span>≤ ¼×</span><span>even</span><span>≥ 4×</span></span>
        </div>
      )}
      <div className="fvt-scroll">
        <table className={cx("fvt-table is-quiet is-compound fvc-table", `is-${color}`)} style={{ "--fvc-tone": tone } as CSSProperties}>
          <thead>
            <tr>
              {design.compound.map((compound, position) => {
                const column = columnAt(block, compound.primary);
                const active = sort !== null && sort.column === column;
                return (
                  <th key={compound.title} scope="col" className={cx(compound.align === "end" && "is-end", position === 0 && "fvc-identity")}
                    aria-sort={active ? (sort!.descending ? "descending" : "ascending") : undefined}>
                    <button type="button" className="fvt-sort" onClick={() => setSort((current) => (
                      current === null || current.column !== column ? { column, descending: false }
                        : current.descending ? null : { column, descending: true }
                    ))}>
                      <span>{compound.title}</span>
                      <span className={cx("fvt-sort__mark", active && "is-active")} aria-hidden="true">{active ? (sort!.descending ? "↓" : "↑") : "↕"}</span>
                    </button>
                  </th>
                );
              })}
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.index} data-table-row="">
                {design.compound.map((compound, position) => {
                  const at = columnAt(block, compound.primary);
                  const primary = at < 0 ? undefined : row.cells[at];
                  const isStored = stats !== null && compound.title === stats.title;
                  const value = isStored ? magnitude(primary) : null;
                  let style: CSSProperties | undefined;
                  if (isStored && value !== null && color === "levels") {
                    style = { "--fvc-share": String(Math.max(0.02, value / stats!.max)) } as CSSProperties;
                  }
                  if (isStored && value !== null && color === "heat") {
                    const fill = fillAt(lut, sharePosition(value, stats!.even, "4x") ?? 0);
                    if (fill !== null) style = { "--fvc-heat": fill.background } as CSSProperties;
                  }
                  return (
                    <td key={compound.title} style={style}
                      className={cx(compound.align === "end" && "is-end", position === 0 && "fvc-identity", isStored && "fvc-stored")}>
                      <div className="fvt-primary">
                        {compound.primaryPrefix && primary?.kind !== "absent" && <span className="fvt-part__word">{compound.primaryPrefix}</span>}
                        {primary === undefined ? null : <DocumentValueView value={primary} openLink={openLink} />}
                      </div>
                      <Parts block={block} compound={compound} row={row} openLink={openLink} />
                      {isStored && color === "levels" && value !== null && <span className="fvc-bar" aria-hidden="true" />}
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </AccountCard>
  );
}
