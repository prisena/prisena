// PROTOTYPE / THROWAWAY. The heat matrix as THE quick look (owner, 2026-09-02:
// it replaces the icicle), on the same tree, palette and controls, with round
// one's metadata lineage ribbon above it on the table page.
//
// Round seven made it the picture of every layer page too. `subject` and
// `depth` pick the layer's axes from `matrixModel.ts`; `link` makes row heads
// and native cells drills and joins the host's one hover id; `rowCap` holds
// the picture to a height, and `expanded` — which the host keeps per layer
// for as long as the tab lives — shows the rest once the reader asks.
// `matrixModel.ts` decides the axes per format and says whether each is a
// layer the format wrote or a classification of its leaves; this view repeats
// that distinction in its captions. Browser Mock only.

import { Fragment, useEffect, useMemo, useState, type CSSProperties, type MouseEvent } from "react";
import type { Formatters } from "../../src/format";
import { useTheme } from "../../src/theme";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { cx } from "../../src/shared/classNames";
import { METRIC_LABEL, emptyLoad, formatLoad, loadOf, sumLoad, type Load } from "./quickLookModel";
import type { LakeNode, LakeTable } from "./lakeModel";
import {
  PALETTES,
  buildPaletteLut,
  fillAt,
  legendGradient,
  paletteSpec,
  type FillColor,
  type PaletteKey,
} from "./lakePalettes";
import { ControlRow, Segmented, useHoverTip } from "./quickLookShared";
import { LakeTip, nodeIdAt, normalised, plural, readings, type LakeControls } from "./LakeIcicle";
import { MetadataRibbon, ribbonSubjects } from "./MetadataRibbon";
import { pathTo, type RoutePath } from "./linkedRoute";
import {
  COLUMN_LIMIT,
  ROW_LIMIT,
  layoutMatrix,
  matrixSource,
  matrixSourceFor,
  type MatrixCell,
  type MatrixHead,
  type MatrixSpec,
} from "./matrixModel";

const PALETTE_KEYS: readonly PaletteKey[] = PALETTES.map((palette) => palette.key);
/** Rows drawn before the reader has to ask for the rest. */
export const DEFAULT_ROW_CAP = 24;

export interface MatrixLink {
  hoverId: string | null;
  onHover(id: string | null): void;
  onNavigate(path: RoutePath): void;
}

export interface LakeMatrixProps {
  table: LakeTable;
  controls: LakeControls;
  formats: Formatters;
  /** The layer page's subject; absent on the table page. */
  subject?: LakeNode;
  depth?: number;
  rowCap?: number;
  /** Whether this layer has been asked to show every row. Kept by the host per layer. */
  expanded?: boolean;
  onExpand?(): void;
  /** Present on a linked layer page: heads and native cells become drills. */
  link?: MatrixLink;
}

function percent(value: number, max: number): string {
  return `${max > 0 ? Math.max(0, Math.min(100, (value / max) * 100)) : 0}%`;
}

/** What a cell is for the reading: the node it IS, or a subject made of its two heads. */
function cellSubject(spec: MatrixSpec, cell: MatrixCell, leafWord: string): LakeNode {
  if (cell.node) return cell.node;
  return {
    id: cell.key,
    kind: `${spec.rowKind} × ${spec.columnKind}`,
    label: `${cell.row.short} × ${cell.column.short}`,
    short: cell.column.short,
    name: `${cell.row.label} × ${cell.column.label}`,
    facts: [
      [spec.rowKind, cell.row.label],
      [spec.columnKind, cell.column.label],
      [leafWord, String(cell.leaves.length)],
    ],
    marks: cell.marks,
    children: [],
    ...cell.load,
  };
}

function headSubject(spec: MatrixSpec, head: MatrixHead, axis: "row" | "column", load: Load): LakeNode {
  if (head.node) return head.node;
  return {
    id: `${axis}:${head.key}`,
    kind: head.folded > 1
      ? `${axis === "row" ? spec.rowKind : spec.columnKind} range`
      : axis === "row" ? spec.rowKind : spec.columnKind,
    label: head.label,
    short: head.short,
    name: head.label,
    facts: head.folded > 1 ? [["Members", String(head.folded)], ["Open", "click to lay the range out"]] : [],
    marks: [],
    children: [],
    ...load,
  };
}

export function LakeMatrix({
  table,
  controls,
  formats,
  subject,
  depth = 0,
  rowCap = DEFAULT_ROW_CAP,
  expanded = false,
  onExpand,
  link,
}: LakeMatrixProps) {
  const source = useMemo(
    () => (subject ? matrixSourceFor(table, subject, depth) : matrixSource(table)),
    [table, subject, depth],
  );
  const { metric, scale, palette } = controls;
  const theme = useTheme().resolvedMode;
  const lut = useMemo(() => buildPaletteLut(palette, theme), [palette, theme]);
  const paletteInfo = paletteSpec(palette);
  const [pinned, setPinned] = useState<LakeNode | null>(null);
  // A folded range opened on either axis: view state, never an address.
  const [rowRange, setRowRange] = useState<MatrixHead | null>(null);
  const [columnRange, setColumnRange] = useState<MatrixHead | null>(null);
  useEffect(() => {
    setPinned(null);
    setRowRange(null);
    setColumnRange(null);
  }, [table, subject]);
  const spec = useMemo(
    () => (source ? layoutMatrix(source, { rows: rowRange?.members, columns: columnRange?.members }) : null),
    [source, rowRange, columnRange],
  );
  const hover = useHoverTip();
  const leafWord = plural(table.leafKind);
  const metricWord = metric === "files" ? leafWord : METRIC_LABEL[metric];
  const tablePage = !subject || depth === 0;

  const totals = useMemo(() => {
    const rows = new Map<string, Load>();
    const columns = new Map<string, Load>();
    let cellMax = 0;
    if (spec) {
      for (const cell of spec.cells.values()) {
        rows.set(cell.row.key, sumLoad([rows.get(cell.row.key) ?? emptyLoad(), cell.load]));
        columns.set(cell.column.key, sumLoad([columns.get(cell.column.key) ?? emptyLoad(), cell.load]));
        cellMax = Math.max(cellMax, loadOf(cell.load, metric));
      }
    }
    let rowMax = 0;
    for (const load of rows.values()) rowMax = Math.max(rowMax, loadOf(load, metric));
    let columnMax = 0;
    for (const load of columns.values()) columnMax = Math.max(columnMax, loadOf(load, metric));
    return { rows, columns, cellMax, rowMax, columnMax };
  }, [spec, metric]);

  const subjects = useMemo(() => {
    const map = tablePage ? ribbonSubjects(table) : new Map<string, LakeNode>();
    if (!spec) return map;
    for (const cell of spec.cells.values()) {
      const item = cellSubject(spec, cell, leafWord);
      map.set(item.id, item);
    }
    for (const row of spec.rows) {
      const item = headSubject(spec, row, "row", totals.rows.get(row.key) ?? emptyLoad());
      map.set(item.id, item);
    }
    for (const column of spec.columns) {
      const item = headSubject(spec, column, "column", totals.columns.get(column.key) ?? emptyLoad());
      map.set(item.id, item);
    }
    return map;
  }, [table, tablePage, spec, totals, leafWord]);

  const headsById = useMemo(() => {
    const map = new Map<string, { head: MatrixHead; axis: "row" | "column" }>();
    if (!spec) return map;
    for (const row of spec.rows) map.set(row.node ? row.node.id : `row:${row.key}`, { head: row, axis: "row" });
    for (const column of spec.columns) map.set(column.node ? column.node.id : `column:${column.key}`, { head: column, axis: "column" });
    return map;
  }, [spec]);

  if (!spec || !source) {
    return (
      <p className="pql-caption">
        {subject
          ? `A ${subject.kind.toLowerCase()} is the deepest addressable unit here; its readings are in its own account.`
          : "This target declares no axes to cross."}
      </p>
    );
  }

  const fillOf = (value: number): FillColor | null => {
    const t = normalised(value, totals.cellMax, scale === "sqrt");
    return t === null ? null : fillAt(lut, t);
  };
  const cellId = (cell: MatrixCell) => (cell.node ? cell.node.id : cell.key);
  const rowId = (row: MatrixHead) => (row.node ? row.node.id : `row:${row.key}`);
  const columnId = (column: MatrixHead) => (column.node ? column.node.id : `column:${column.key}`);
  /** A node a linked page can open: real, addressable, and not the page itself. */
  const drillPath = (node: LakeNode | null): RoutePath | null => {
    if (!link || !node || node === subject || node.id === table.root.id) return null;
    return pathTo(table.root, node.id);
  };
  const onClick = (event: MouseEvent<HTMLElement>) => {
    const id = nodeIdAt(event.target);
    if (!id) return;
    const head = headsById.get(id);
    if (head?.head.members) {
      // A range opens in place; it is a view, not a selection.
      if (head.axis === "row") setRowRange(head.head);
      else setColumnRange(head.head);
      return;
    }
    const item = subjects.get(id);
    const path = drillPath(head?.head.node ?? item ?? null);
    if (path && link) {
      link.onNavigate(path);
      return;
    }
    if (item) setPinned(item);
    controls.onSelect(id);
  };
  const onMouseMove = (event: MouseEvent<HTMLElement>) => {
    hover.handlers.onMouseMove(event);
    link?.onHover(nodeIdAt(event.target));
  };
  const onMouseLeave = () => {
    hover.handlers.onMouseLeave();
    link?.onHover(null);
  };

  const shownRows = expanded ? spec.rows : spec.rows.slice(0, rowCap);
  const hiddenRows = spec.rows.length - shownRows.length;
  const gridStyle: CSSProperties = {
    gridTemplateColumns: `minmax(112px, 168px) repeat(${spec.columns.length}, minmax(20px, 1fr)) minmax(104px, 150px)`,
  };
  const flags = [...new Set([...spec.cells.values()].flatMap((cell) => cell.marks))];
  const folded = spec.rows.some((row) => row.folded > 1) || spec.columns.some((column) => column.folded > 1);
  const derived = !spec.rowsNative || !spec.columnsNative;
  const zoomed = rowRange !== null || columnRange !== null;
  const tipNode = hover.tip ? subjects.get(hover.tip.id) : undefined;
  const isHover = (id: string) => link?.hoverId === id;

  const legend = (
    <div className="pql-legend pql-legend--continuous" aria-label={`Colour scale: ${metricWord} per cell`}>
      <span className="pql-legend__caption">
        {metricWord} per cell · {spec.rowKind.toLowerCase()} × {spec.columnKind.toLowerCase()}
        {zoomed ? " · within the opened range" : ""}
        {scale === "sqrt" ? " · √" : ""}
      </span>
      <span className="pql-legend__min">0</span>
      <span className="pql-legend__gradient" style={{ backgroundImage: legendGradient(lut) }} aria-hidden="true" />
      <span className="pql-legend__max">{formatLoad(formats, metric, totals.cellMax)}</span>
    </div>
  );

  return (
    <div
      className={cx("pql-variant", link && "pql-linked")}
      onMouseMove={onMouseMove}
      onMouseLeave={onMouseLeave}
      onFocus={hover.handlers.onFocus}
      onBlur={hover.handlers.onBlur}
      onClick={onClick}
    >
      <ControlRow controls={controls} leafWord={leafWord} legend={legend}>
        <Segmented
          label="Palette"
          value={palette}
          options={PALETTE_KEYS}
          render={(key) => paletteSpec(key).name}
          onChange={controls.onPalette}
        />
      </ControlRow>
      <p className={cx("pql-caption", "pql-palette-note", !paletteInfo.cvdSafe && "is-caveat")}>{paletteInfo.note}</p>

      {tablePage && <MetadataRibbon table={table} selectedId={controls.selectedId} formats={formats} />}

      <p className="pql-caption">
        One cell per {spec.rowKind.toLowerCase()} × {spec.columnKind.toLowerCase()}, all on one
        scale, so a dark column is a hot {spec.columnKind.toLowerCase()} and a dark row a heavy{" "}
        {spec.rowKind.toLowerCase()}. Dots count the {leafWord.toLowerCase()} in a cell
        {flags.length ? `; a corner mark flags ${flags.join(", ")}` : ""}. Margins total each edge.
        {folded || zoomed
          ? ` Past ${ROW_LIMIT} rows or ${COLUMN_LIMIT} columns, consecutive heads fold into ranges; click a range head to open it.`
          : ""}
        {link
          ? ` Click a ${spec.rowKind.toLowerCase()} head${spec.columnsNative ? ` or a cell` : ""} to open its page; hover lights the same node in the Outline and the ledger below.`
          : ""}
      </p>
      <p className={cx("pql-caption", derived && "is-caveat")}>{spec.note}</p>

      {zoomed && (
        <nav className="pql-ic-crumbs" aria-label="Opened ranges">
          <span className="pql-ic-crumbs__item">
            <button
              type="button"
              onClick={(event) => {
                event.stopPropagation();
                setRowRange(null);
                setColumnRange(null);
              }}
            >
              {subject ? subject.label : table.name} · every {spec.rowKind.toLowerCase()}
            </button>
          </span>
          {rowRange && (
            <span className="pql-ic-crumbs__item">
              <span aria-hidden="true">›</span>
              <button type="button" aria-current="location" onClick={(event) => event.stopPropagation()}>
                {spec.rowKind.toLowerCase()}s {rowRange.label} · {rowRange.folded}
              </button>
            </span>
          )}
          {columnRange && (
            <span className="pql-ic-crumbs__item">
              <span aria-hidden="true">›</span>
              <button type="button" aria-current="location" onClick={(event) => event.stopPropagation()}>
                {spec.columnKind.toLowerCase()}s {columnRange.label} · {columnRange.folded}
              </button>
            </span>
          )}
        </nav>
      )}

      <div
        className="pql-matrix"
        style={gridStyle}
        role="grid"
        aria-label={`${spec.rowKind} by ${spec.columnKind} load matrix`}
      >
        <div className="pql-mx-corner" role="presentation">
          <span>{spec.rowKind} ↓</span>
          <span>{spec.columnKind} →</span>
        </div>
        {spec.columns.map((column) => (
          <button
            key={column.key}
            type="button"
            className={cx(
              "pql-mx-head",
              "is-button",
              !spec.columnsNative && "is-derived",
              column.members && "is-range",
              isHover(columnId(column)) && "is-hover",
            )}
            data-node={columnId(column)}
            title={column.members ? `${column.label} — click to open` : column.label}
            role="columnheader"
          >
            {column.short}
          </button>
        ))}
        <div className="pql-mx-head is-margin" role="columnheader">Σ {spec.rowKind.toLowerCase()}</div>

        {shownRows.map((row) => {
          const rowTotal = totals.rows.get(row.key) ?? emptyLoad();
          const drill = Boolean(link && row.node && !row.members && row.node !== subject);
          return (
            <Fragment key={row.key}>
              <button
                type="button"
                className={cx(
                  "pql-mx-rowhead",
                  !spec.rowsNative && "is-derived",
                  row.members && "is-range",
                  drill && "is-drill",
                  controls.selectedId === rowId(row) && "is-selected",
                  isHover(rowId(row)) && "is-hover",
                )}
                data-node={rowId(row)}
                title={row.members ? `${row.label} — click to open` : drill ? `${row.label} — open its page` : row.label}
                role="rowheader"
              >
                {row.label}
                {drill && <span className="pql-mx-rowhead__drill" aria-hidden="true">›</span>}
              </button>
              {spec.columns.map((column) => {
                const cell = spec.cells.get(`${row.key}|${column.key}`);
                const value = cell ? loadOf(cell.load, metric) : 0;
                const fill = cell ? fillOf(value) : null;
                if (!cell || !fill) {
                  return (
                    <div
                      key={column.key}
                      className="pql-mx-cell is-empty"
                      role="gridcell"
                      aria-label={`${row.label} × ${column.label}: ${cell ? `no ${metricWord.toLowerCase()}` : "nothing"}`}
                    />
                  );
                }
                const id = cellId(cell);
                return (
                  <button
                    key={column.key}
                    type="button"
                    role="gridcell"
                    className={cx(
                      "pql-mx-cell",
                      cell.marks.length > 0 && "is-dv",
                      Boolean(drillPath(cell.node)) && "is-drill",
                      controls.selectedId === id && "is-selected",
                      isHover(id) && "is-hover",
                    )}
                    data-node={id}
                    style={{ background: fill.background, color: fill.ink, "--pql-ink": fill.ink } as CSSProperties}
                    aria-label={`${row.label} × ${column.label}: ${formatLoad(formats, metric, value)}`}
                  >
                    <span className="pql-mx-dots" aria-hidden="true">
                      {Array.from({ length: Math.min(6, cell.leaves.length) }, (_, index) => <i key={index} />)}
                      {cell.leaves.length > 6 && <b>+</b>}
                    </span>
                  </button>
                );
              })}
              <div className="pql-mx-margin" role="gridcell">
                <span className="pql-bar" aria-hidden="true">
                  <i style={{ width: percent(loadOf(rowTotal, metric), totals.rowMax) }} />
                </span>
                <small>{formatLoad(formats, metric, loadOf(rowTotal, metric))}</small>
              </div>
            </Fragment>
          );
        })}

        {hiddenRows > 0 && (
          <div className="pql-mx-load" role="row" style={{ gridColumn: "1 / -1" }}>
            <button
              type="button"
              onClick={(event) => {
                event.stopPropagation();
                onExpand?.();
              }}
              disabled={!onExpand}
            >
              <WorkbenchIcon name="chevronDown" />
              Show all {formats.number(spec.rows.length)} {plural(spec.rowKind).toLowerCase()} · {formats.number(hiddenRows)} more
            </button>
            <span>
              {formats.number(shownRows.length)} of {formats.number(spec.rows.length)} drawn. Loads once; this layer
              stays loaded until the tab closes. The margins and totals below already count every row.
            </span>
          </div>
        )}

        <div className="pql-mx-head is-margin" role="rowheader">Σ {spec.columnKind.toLowerCase()}</div>
        {spec.columns.map((column) => {
          const columnTotal = totals.columns.get(column.key) ?? emptyLoad();
          return (
            <div key={column.key} className="pql-mx-margin is-column" role="gridcell">
              <span className="pql-bar is-vertical" aria-hidden="true">
                <i style={{ height: percent(loadOf(columnTotal, metric), totals.columnMax) }} />
              </span>
              <small>{formatLoad(formats, metric, loadOf(columnTotal, metric))}</small>
            </div>
          );
        })}
        <div className="pql-mx-total" role="gridcell">
          <small>{zoomed ? "opened range" : subject ? subject.label : table.name}</small>
          <strong>
            {formatLoad(
              formats,
              metric,
              [...totals.rows.values()].reduce((sum, load) => sum + loadOf(load, metric), 0),
            )}
          </strong>
        </div>
      </div>

      {!link && <MatrixSelection node={pinned} spec={spec} controls={controls} formats={formats} />}
      {tipNode && hover.tip && (
        <LakeTip node={tipNode} x={hover.tip.x} y={hover.tip.y} formats={formats} />
      )}
      <details className="pql-twin">
        <summary>As a table — every cell's {metricWord.toLowerCase()}, without colour</summary>
        <div className="pql-ledger-scroll is-compact">
          <table className="pql-ledger">
            <thead>
              <tr>
                <th scope="col">{spec.rowKind}</th>
                {spec.columns.map((column) => (
                  <th key={column.key} scope="col" className="is-number" title={column.label}>{column.short}</th>
                ))}
                <th scope="col" className="is-number">Σ</th>
              </tr>
            </thead>
            <tbody>
              {spec.rows.map((row) => (
                <tr key={row.key} className="pql-ledger__row">
                  <td title={row.label}>{row.label}</td>
                  {spec.columns.map((column) => {
                    const cell = spec.cells.get(`${row.key}|${column.key}`);
                    return (
                      <td key={column.key} className="is-number">
                        {cell ? formatLoad(formats, metric, loadOf(cell.load, metric)) : "—"}
                      </td>
                    );
                  })}
                  <td className="is-number">
                    {formatLoad(formats, metric, loadOf(totals.rows.get(row.key) ?? emptyLoad(), metric))}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
    </div>
  );
}

function MatrixSelection({
  node,
  spec,
  controls,
  formats,
}: {
  node: LakeNode | null;
  spec: MatrixSpec;
  controls: LakeControls;
  formats: Formatters;
}) {
  if (!node) {
    return (
      <p className="pql-selection is-empty">
        Click a cell or a head to pin it here. Hover or focus shows the same reading; a range
        head opens instead.
      </p>
    );
  }
  const drill = node.children.length > 0 || (spec.rowsNative && node.kind === spec.rowKind)
    ? `Open in the ${node.kind.toLowerCase()} account`
    : `Open the ${spec.rowKind.toLowerCase()} this cell is in`;
  return (
    <div className="pql-selection" role="status">
      <span className="pql-tip__kind">{node.kind}</span>
      <strong>{node.name}</strong>
      <span className="pql-selection__facts">
        {readings(node, formats).map(([term, value]) => (
          <span key={term}>
            <em>{term}</em> {value}
          </span>
        ))}
      </span>
      <button type="button" className="pql-selection__drill" title="Prototype: the drill is inert">
        {drill}
        <WorkbenchIcon name="chevron" />
      </button>
      <button
        type="button"
        className="pql-selection__clear"
        aria-label="Clear selection"
        onClick={(event) => {
          event.stopPropagation();
          controls.onSelect(null);
        }}
      >
        <WorkbenchIcon name="close" />
      </button>
    </div>
  );
}
