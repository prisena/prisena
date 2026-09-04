// PROTOTYPE / THROWAWAY. Variant C, round two — the selected icicle, grown to
// meet three demands the owner set after choosing it:
//
//   scale    a row with more members than can be drawn folds consecutive
//            siblings into ranges (count-based, like the Outline's range
//            nodes); nodes narrower than a pixel and a half are not drawn and
//            not descended; a click zooms so every fold can be opened;
//   colour   a continuous palette instead of six steps, with the
//            traffic-light heat ramp the owner asked for beside a
//            colour-blind-safe one and the validated mono ramp, and a scope
//            switch so the scale can follow the zoom;
//   formats  one picture for Paimon, Iceberg, Delta and Hudi, each drawn in
//            its own layer vocabulary — the gutter reads it off the nodes.
//
// Browser Mock only: no native bridge, decoder, source, or remote request.

import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import type { Formatters } from "../../src/format";
import { useTheme } from "../../src/theme";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { cx } from "../../src/shared/classNames";
import { METRIC_LABEL, formatLoad, loadOf, type LoadMetric } from "./quickLookModel";
import {
  binChildren,
  countDescendants,
  maxByKindWithin,
  resolvePath,
  type LakeNode,
  type LakeTable,
} from "./lakeModel";
import {
  PALETTES,
  buildPaletteLut,
  fillAt,
  legendGradient,
  paletteSpec,
  type FillColor,
  type PaletteKey,
} from "./lakePalettes";
import {
  ControlRow,
  Segmented,
  useElementWidth,
  useHoverTip,
  type QuickLookControls,
} from "./quickLookShared";
import { MetadataFacet, metadataSubjects } from "./MetadataFacet";

export type LakeScope = "focus" | "table";

export interface LakeControls extends QuickLookControls {
  palette: PaletteKey;
  onPalette(palette: PaletteKey): void;
  scope: LakeScope;
  onScope(scope: LakeScope): void;
}

export interface LakeIcicleProps {
  table: LakeTable;
  controls: LakeControls;
  formats: Formatters;
}

export const LAYER = 38;
/** Narrower than this is not drawn and not descended into. */
export const MIN_DRAW_PX = 1.5;
export const LABEL_PX = 56;
export const SHORT_PX = 22;

const PALETTE_KEYS: readonly PaletteKey[] = PALETTES.map((palette) => palette.key);
const SCOPES: readonly LakeScope[] = ["focus", "table"];
const SCOPE_LABEL: Record<LakeScope, string> = { focus: "Zoomed", table: "Whole table" };

export interface Placed {
  node: LakeNode;
  row: number;
  /** Percent of the focused node's width. */
  x: number;
  w: number;
  /** Ids from the focus (exclusive) down to this node (inclusive). */
  pathIds: string[];
}

export function placeTree(focus: LakeNode, pixelWidth: number): Placed[] {
  const out: Placed[] = [];
  const visit = (node: LakeNode, x: number, w: number, row: number, pathIds: string[]) => {
    out.push({ node, row, x, w, pathIds });
    const kids = binChildren(node);
    const total = kids.reduce((sum, kid) => sum + kid.bytes, 0);
    if (total <= 0) return;
    let cursor = x;
    for (const kid of kids) {
      const width = (w * kid.bytes) / total;
      if ((width / 100) * pixelWidth >= MIN_DRAW_PX) {
        visit(kid, cursor, width, row + 1, [...pathIds, kid.id]);
      }
      cursor += width;
    }
  };
  visit(focus, 0, 100, 0, []);
  return out;
}

export function nodeIdAt(target: EventTarget | null): string | null {
  const element = target instanceof Element ? target.closest<HTMLElement>("[data-node]") : null;
  return element?.dataset.node ?? null;
}

export function normalised(value: number, max: number, sqrt: boolean): number | null {
  if (value <= 0 || max <= 0) return null;
  const t = Math.min(1, value / max);
  return sqrt ? Math.sqrt(t) : t;
}

export function LakeIcicle({ table, controls, formats }: LakeIcicleProps) {
  const { metric, scale, palette, scope } = controls;
  const theme = useTheme().resolvedMode;
  const lut = useMemo(() => buildPaletteLut(palette, theme), [palette, theme]);
  const spec = paletteSpec(palette);

  const [focusIds, setFocusIds] = useState<string[]>([]);
  const [pinned, setPinned] = useState<LakeNode | null>(null);
  useEffect(() => {
    setFocusIds([]);
    setPinned(null);
  }, [table]);

  const path = useMemo(() => resolvePath(table.root, focusIds), [table, focusIds]);
  const focus = path[path.length - 1];
  const ref = useRef<HTMLDivElement>(null);
  const width = useElementWidth(ref, 900);
  const placed = useMemo(() => placeTree(focus, width), [focus, width]);
  const rowCount = placed.reduce((deepest, item) => Math.max(deepest, item.row), 0) + 1;
  const rowKinds = useMemo(
    () => Array.from({ length: rowCount }, (_, row) =>
      placed.find((item) => item.row === row)?.node.kind ?? ""),
    [placed, rowCount],
  );
  const scopeRoot = scope === "focus" ? focus : table.root;
  const maxByKind = useMemo(() => maxByKindWithin(scopeRoot, metric), [scopeRoot, metric]);

  const fillFor = (node: LakeNode): FillColor | null => {
    const t = normalised(loadOf(node, metric), maxByKind.get(node.kind) ?? 0, scale === "sqrt");
    return t === null ? null : fillAt(lut, t);
  };

  const metadata = useMemo(() => metadataSubjects(table), [table]);

  const drawnById = useMemo(() => {
    const map = new Map<string, LakeNode>(metadata);
    for (const item of placed) map.set(item.node.id, item.node);
    return map;
  }, [placed, metadata]);

  const hover = useHoverTip();
  const onClick = (event: MouseEvent<HTMLElement>) => {
    const id = nodeIdAt(event.target);
    if (!id) return;
    const node = drawnById.get(id);
    if (node) setPinned(node);
    controls.onSelect(id);
  };
  const zoomTo = (item: Placed) => setFocusIds([...focusIds, ...item.pathIds]);

  const deepestKind = rowKinds[rowKinds.length - 1] ?? "";
  const legendMax = maxByKind.get(deepestKind) ?? 0;
  const leafWord = plural(table.leafKind);
  const metricWord = metric === "files" ? leafWord : METRIC_LABEL[metric];
  const descendants = useMemo(() => countDescendants(table.root), [table]);
  const tipNode = hover.tip ? drawnById.get(hover.tip.id) : undefined;

  return (
    <div className="pql-variant" {...hover.handlers} onClick={onClick}>
      <ControlRow
        controls={controls}
        leafWord={leafWord}
        legend={(
          <div className="pql-legend pql-legend--continuous" aria-label={`Colour scale: ${metricWord} per ${deepestKind}`}>
            <span className="pql-legend__caption">
              {metricWord} per {deepestKind.toLowerCase()} ·{" "}
              {scope === "focus" ? "within the zoom" : "whole table"}
              {scale === "sqrt" ? " · √" : ""}
            </span>
            <span className="pql-legend__min">0</span>
            <span className="pql-legend__gradient" style={{ backgroundImage: legendGradient(lut) }} aria-hidden="true" />
            <span className="pql-legend__max">{formatLoad(formats, metric, legendMax)}</span>
          </div>
        )}
      >
        <Segmented
          label="Palette"
          value={palette}
          options={PALETTE_KEYS}
          render={(key) => paletteSpec(key).name}
          onChange={controls.onPalette}
        />
        <Segmented
          label="Scope"
          value={scope}
          options={SCOPES}
          render={(key) => SCOPE_LABEL[key]}
          onChange={controls.onScope}
        />
      </ControlRow>
      <p className={cx("pql-caption", "pql-palette-note", !spec.cvdSafe && "is-caveat")}>{spec.note}</p>

      <MetadataFacet
        table={table}
        lut={lut}
        scale={scale}
        selectedId={controls.selectedId}
        formats={formats}
      />

      <p className="pql-caption">
        Each row is the row above split by bytes, so width is share of the parent and
        the stack is containment in {table.containment}. Fill is{" "}
        {metricWord.toLowerCase()}, each row against its own largest member
        {scope === "focus" ? " inside the zoom" : " in the whole table"}. Rows with more
        than 96 members fold consecutive siblings into ranges; click any node with
        children to zoom. {formats.number(descendants)} nodes in this table; only what is
        wider than {MIN_DRAW_PX}px is drawn.
      </p>
      {legendMax === 0 && (
        <p className="pql-caption is-caveat">
          {plural(deepestKind)} declare no {metricWord.toLowerCase()} of their own, so
          that row draws as surface. The reading belongs to the layer that declares
          it — colour by bytes to see this one.
        </p>
      )}
      <nav className="pql-ic-crumbs" aria-label="Icicle focus">
        {path.map((node, index) => (
          <span key={node.id} className="pql-ic-crumbs__item">
            {index > 0 && <span aria-hidden="true">›</span>}
            <button
              type="button"
              onClick={(event) => {
                event.stopPropagation();
                setFocusIds(focusIds.slice(0, index));
              }}
              aria-current={index === path.length - 1 ? "location" : undefined}
            >
              {index === 0 ? table.name : node.label}
            </button>
          </span>
        ))}
        <span className="pql-ic-crumbs__bytes">
          {formats.bytes(focus.bytes)} · {formats.number(focus.fileCount)}{" "}
          {leafWord.toLowerCase()}
        </span>
      </nav>
      <div className="pql-icicle-wrap">
        <div className="pql-ic-gutter" aria-hidden="true">
          {rowKinds.map((kind, row) => <span key={row}>{kind}</span>)}
        </div>
        <div ref={ref} className="pql-icicle" style={{ height: rowCount * LAYER }}>
          {placed.map((item) => {
            const pixels = (item.w / 100) * width;
            const isRoot = item.row === 0;
            const fill = isRoot ? null : fillFor(item.node);
            const zoomable = !isRoot && item.node.children.length > 0;
            return (
              <button
                key={item.node.id}
                type="button"
                className={cx(
                  "pql-ic-node",
                  isRoot && "is-root",
                  item.node.bin && "is-bin",
                  !isRoot && !fill && "is-empty",
                  zoomable && "is-zoomable",
                  controls.selectedId === item.node.id && "is-selected",
                )}
                data-node={item.node.id}
                style={{
                  left: `${item.x}%`,
                  width: `calc(${item.w}% - 1px)`,
                  top: item.row * LAYER,
                  background: fill?.background,
                  color: fill?.ink,
                }}
                title={item.node.name}
                onClick={zoomable ? () => zoomTo(item) : undefined}
              >
                {isRoot
                  ? `${item.node.label} · ${formats.bytes(item.node.bytes)}`
                  : pixels >= LABEL_PX
                    ? item.node.label
                    : pixels >= SHORT_PX
                      ? item.node.short
                      : ""}
              </button>
            );
          })}
        </div>
      </div>

      <LakeSelection node={pinned} controls={controls} formats={formats} />
      {tipNode && hover.tip && (
        <LakeTip node={tipNode} x={hover.tip.x} y={hover.tip.y} formats={formats} />
      )}
      <details className="pql-twin">
        <summary>As a table — the zoomed node's members, without colour</summary>
        <LakeLedger focus={focus} controls={controls} formats={formats} fillFor={fillFor} />
      </details>
    </div>
  );
}

/** "Page" → "Pages". Every leaf kind in the catalog pluralises this way. */
export function plural(word: string): string {
  return `${word}s`;
}

/**
 * A node's readings for a tooltip or a pinned strip: its own facts first, then
 * the load. First-stated wins — a matrix cell for a Hudi partition already
 * states "Files" as its leaf count, and the rows are keyed by term.
 */
export function readings(node: LakeNode, formats: Formatters): Array<[string, string]> {
  const rows: Array<[string, string]> = [
    ...node.facts,
    ["Bytes", formats.bytes(node.bytes)],
    ["Physical records", node.records > 0 ? formats.number(node.records) : "—"],
    ["Delete records", node.deleteRecords > 0 ? formats.number(node.deleteRecords) : "—"],
    ["Files", formats.number(node.fileCount)],
    ...(node.marks.length ? [["Marks", node.marks.join(" · ")] as [string, string]] : []),
  ];
  const seen = new Set<string>();
  return rows.filter(([term]) => {
    if (seen.has(term)) return false;
    seen.add(term);
    return true;
  });
}

export function LakeTip({ node, x, y, formats }: { node: LakeNode; x: number; y: number; formats: Formatters }) {
  const flip = x > window.innerWidth - 300;
  return (
    <div
      className="pql-tip"
      role="tooltip"
      style={{ left: flip ? x - 12 : x + 14, top: y + 14, transform: flip ? "translateX(-100%)" : undefined }}
    >
      <span className="pql-tip__kind">{node.kind}</span>
      <strong>{node.name}</strong>
      <dl>
        {readings(node, formats).map(([term, value]) => (
          <div key={term}>
            <dt>{term}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}

function LakeSelection({
  node,
  controls,
  formats,
}: {
  node: LakeNode | null;
  controls: LakeControls;
  formats: Formatters;
}) {
  if (!node) {
    return (
      <p className="pql-selection is-empty">
        Click a mark to pin it here. Hover or focus shows the same reading; a node with
        children also zooms.
      </p>
    );
  }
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
        Open in the {node.kind.toLowerCase()} account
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

function LakeLedger({
  focus,
  controls,
  formats,
  fillFor,
}: {
  focus: LakeNode;
  controls: LakeControls;
  formats: Formatters;
  fillFor(node: LakeNode): FillColor | null;
}) {
  const [open, setOpen] = useState<ReadonlySet<string>>(() => new Set());
  const metric: LoadMetric = controls.metric;
  const rows = useMemo(() => {
    const out: Array<{ node: LakeNode; parent: LakeNode; depth: number; expandable: boolean }> = [];
    const visit = (parent: LakeNode, depth: number) => {
      for (const child of binChildren(parent)) {
        out.push({ node: child, parent, depth, expandable: child.children.length > 0 });
        if (open.has(child.id)) visit(child, depth + 1);
      }
    };
    visit(focus, 0);
    return out;
  }, [focus, open]);
  const toggle = (id: string, event: MouseEvent<HTMLButtonElement>) => {
    event.stopPropagation();
    setOpen((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };
  return (
    <div className="pql-ledger-scroll is-compact">
      <table className="pql-ledger">
        <colgroup>
          <col />
          <col className="pql-ledger__col-number" />
          <col className="pql-ledger__col-number" />
          <col className="pql-ledger__col-number" />
          <col className="pql-ledger__col-number" />
          <col className="pql-ledger__col-share" />
        </colgroup>
        <thead>
          <tr>
            <th scope="col">Node</th>
            <th scope="col" className="is-number">Files</th>
            <th scope="col" className="is-number">Bytes</th>
            <th scope="col" className="is-number">Records</th>
            <th scope="col" className="is-number">Deletes</th>
            <th scope="col" className="pql-ledger__share">Share of parent</th>
          </tr>
        </thead>
        <tbody>
          {rows.map(({ node, parent, depth, expandable }) => {
            const whole = loadOf(parent, metric);
            const share = whole > 0 ? loadOf(node, metric) / whole : null;
            const fill = fillFor(node);
            return (
              <tr
                key={node.id}
                className={cx("pql-ledger__row", controls.selectedId === node.id && "is-selected")}
                data-node={node.id}
              >
                <td>
                  <div className="pql-ledger__name" style={{ paddingInlineStart: depth * 18 }}>
                    {expandable ? (
                      <button
                        type="button"
                        className={cx("pql-ledger__toggle", open.has(node.id) && "is-open")}
                        aria-expanded={open.has(node.id)}
                        aria-label={`${open.has(node.id) ? "Collapse" : "Expand"} ${node.label}`}
                        onClick={(event) => toggle(node.id, event)}
                      >
                        <WorkbenchIcon name="chevron" />
                      </button>
                    ) : (
                      <span className="pql-ledger__toggle is-leaf" />
                    )}
                    <i
                      className={cx("pql-swatch", !fill && "pql-step-0")}
                      style={fill ? { background: fill.background } : undefined}
                      aria-hidden="true"
                    />
                    <button type="button" className="pql-ledger__title" title={node.name}>
                      {node.label}
                    </button>
                    <span className="pql-ledger__kind">{node.kind}</span>
                  </div>
                </td>
                <td className="is-number">{formats.number(node.fileCount)}</td>
                <td className="is-number">{formats.bytes(node.bytes)}</td>
                <td className="is-number">{node.records > 0 ? formats.number(node.records) : "—"}</td>
                <td className="is-number">{node.deleteRecords > 0 ? formats.number(node.deleteRecords) : "—"}</td>
                <td className="pql-ledger__share">
                  {share !== null && (
                    <>
                      <span className="pql-share" style={{ "--share": `${Math.min(100, share * 100)}%` } as React.CSSProperties} aria-hidden="true">
                        <i />
                      </span>
                      <small>{formats.decimal(share * 100, 1)}%</small>
                    </>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
