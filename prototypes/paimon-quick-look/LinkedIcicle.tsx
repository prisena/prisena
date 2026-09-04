// SUPERSEDED — NOT RENDERED BY THE PROTOTYPE. Round four's linked picture was
// the icicle with rails; round seven put the matrix on every layer page
// instead (`LakeMatrix` with `subject`, `depth` and `link`), after the owner
// chose the matrix as the quick look. Nothing imports this file any more. It is
// kept as the record of the linkage's first form — the rails, the leaf legend
// — and not as a design to port from.

// PROTOTYPE / THROWAWAY. Variant E — the icicle as the page's address.
//
// Round three's picture sat on the Overview and zoomed privately. Here the
// picture and the layer pages share one route: the page's subject is the
// picture's focus, the focus's ancestors are drawn above it as compressed
// "rails" of their siblings with the current one lit, and clicking any node
// opens that node's own page. Hovering a node lights the same node in the
// Outline and in the page's ledger, and the other way round, through one
// hover id the host owns. Browser Mock only.

import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import type { Formatters } from "../../src/format";
import { useTheme } from "../../src/theme";
import { cx } from "../../src/shared/classNames";
import { METRIC_LABEL, formatLoad, loadOf } from "./quickLookModel";
import {
  binChildren,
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
import { ControlRow, Segmented, useElementWidth, useHoverTip } from "./quickLookShared";
import {
  LABEL_PX,
  LAYER,
  LakeTip,
  SHORT_PX,
  nodeIdAt,
  normalised,
  placeTree,
  plural,
  type LakeControls,
  type LakeScope,
  type Placed,
} from "./LakeIcicle";
import { pathTo, routeNodes, type RoutePath } from "./linkedRoute";

export interface LinkedIcicleProps {
  table: LakeTable;
  route: RoutePath;
  onNavigate(path: RoutePath): void;
  hoverId: string | null;
  onHover(id: string | null): void;
  controls: LakeControls;
  formats: Formatters;
  /** Strip placement: rails and rows shrink and the controls leave. */
  compact?: boolean;
}

const PALETTE_KEYS: readonly PaletteKey[] = PALETTES.map((palette) => palette.key);
const SCOPES: readonly LakeScope[] = ["focus", "table"];
const SCOPE_LABEL: Record<LakeScope, string> = { focus: "This page", table: "Whole file" };

interface Rail {
  parent: LakeNode;
  current: LakeNode;
  siblings: LakeNode[];
}

export function LinkedIcicle({
  table,
  route,
  onNavigate,
  hoverId,
  onHover,
  controls,
  formats,
  compact = false,
}: LinkedIcicleProps) {
  const { metric, scale, palette, scope } = controls;
  const theme = useTheme().resolvedMode;
  const lut = useMemo(() => buildPaletteLut(palette, theme), [palette, theme]);
  const spec = paletteSpec(palette);
  const RAIL = compact ? 16 : 22;
  const ROW = compact ? 26 : LAYER;

  const nodes = useMemo(() => routeNodes(table, route), [table, route]);
  const focus = nodes[nodes.length - 1];

  // A range bin is view state below the page's subject: opening one does not
  // change the address, because a range has no page. Kept per focus so the
  // view resets when the route moves.
  const [binView, setBinView] = useState<{ focusId: string; ids: string[] }>({ focusId: "", ids: [] });
  useEffect(() => {
    setBinView((current) => (current.focusId === focus.id ? current : { focusId: focus.id, ids: [] }));
  }, [focus]);
  const view = useMemo(
    () => resolvePath(focus, binView.focusId === focus.id ? binView.ids : []),
    [focus, binView],
  );
  const viewFocus = view[view.length - 1];

  const ref = useRef<HTMLDivElement>(null);
  const width = useElementWidth(ref, 900);
  const placed = useMemo(() => placeTree(viewFocus, width), [viewFocus, width]);
  const rowCount = placed.reduce((deepest, item) => Math.max(deepest, item.row), 0) + 1;
  const rowKinds = useMemo(
    () => Array.from({ length: rowCount }, (_, row) =>
      placed.find((item) => item.row === row)?.node.kind ?? ""),
    [placed, rowCount],
  );

  const rails: Rail[] = useMemo(
    () => nodes.slice(1).map((current, index) => ({
      parent: nodes[index],
      current,
      siblings: binChildren(nodes[index]),
    })),
    [nodes],
  );

  // Rails always read against the whole file — they answer "where am I in
  // it" — while the rows below follow the scope switch like the Overview did.
  const railMax = useMemo(() => maxByKindWithin(table.root, metric), [table, metric]);
  const scopeRoot = scope === "focus" ? viewFocus : table.root;
  const maxByKind = useMemo(() => maxByKindWithin(scopeRoot, metric), [scopeRoot, metric]);
  const fillWith = (max: Map<string, number>) => (node: LakeNode): FillColor | null => {
    const t = normalised(loadOf(node, metric), max.get(node.kind) ?? 0, scale === "sqrt");
    return t === null ? null : fillAt(lut, t);
  };
  const railFill = fillWith(railMax);
  const rowFill = fillWith(maxByKind);

  const drawn = useMemo(() => {
    const map = new Map<string, { node: LakeNode; placed?: Placed }>();
    for (const rail of rails) for (const sibling of rail.siblings) map.set(sibling.id, { node: sibling });
    for (const item of placed) map.set(item.node.id, { node: item.node, placed: item });
    return map;
  }, [rails, placed]);

  const hover = useHoverTip();
  const onMouseMove = (event: MouseEvent<HTMLElement>) => {
    hover.handlers.onMouseMove(event);
    onHover(nodeIdAt(event.target));
  };
  const onMouseLeave = () => {
    hover.handlers.onMouseLeave();
    onHover(null);
  };
  const onClick = (event: MouseEvent<HTMLElement>) => {
    const id = nodeIdAt(event.target);
    if (!id) return;
    const entry = drawn.get(id);
    if (!entry) return;
    if (entry.node.bin) {
      // Open the range in place. Real ancestors on the way down become the
      // address; the bins from the first one onward stay view state.
      const ids = entry.placed?.pathIds ?? [];
      const firstBin = ids.findIndex((step) => drawn.get(step)?.node.bin);
      const real = firstBin === -1 ? ids : ids.slice(0, firstBin);
      const bins = firstBin === -1 ? [] : ids.slice(firstBin);
      const nextFocusId = real.length ? real[real.length - 1] : focus.id;
      setBinView({ focusId: nextFocusId, ids: bins });
      if (real.length) onNavigate([...route, ...real]);
      return;
    }
    const path = pathTo(table.root, id);
    if (path) onNavigate(path);
  };

  const leafWord = plural(table.leafKind);
  const metricWord = metric === "files" ? leafWord : METRIC_LABEL[metric];
  // At a leaf nothing lies below the line, so the legend would read "0". The
  // reading that exists there is the leaf against its siblings in the rail.
  const atLeaf = placed.length <= 1;
  const deepestKind = atLeaf ? focus.kind : rowKinds[rowKinds.length - 1] ?? "";
  const legendMax = atLeaf
    ? railMax.get(focus.kind) ?? 0
    : maxByKind.get(deepestKind) ?? 0;
  const tipEntry = hover.tip ? drawn.get(hover.tip.id) : undefined;
  const isCurrent = (rail: Rail, sibling: LakeNode) =>
    sibling.id === rail.current.id || Boolean(sibling.bin && sibling.children.includes(rail.current));

  const legend = (
    <div className="pql-legend pql-legend--continuous" aria-label={`Colour scale: ${metricWord} per ${deepestKind}`}>
      <span className="pql-legend__caption">
        {metricWord} per {deepestKind.toLowerCase()} ·{" "}
        {atLeaf ? "among its siblings" : scope === "focus" ? "this page" : "whole file"}
        {scale === "sqrt" ? " · √" : ""}
      </span>
      <span className="pql-legend__min">0</span>
      <span className="pql-legend__gradient" style={{ backgroundImage: legendGradient(lut) }} aria-hidden="true" />
      <span className="pql-legend__max">{formatLoad(formats, metric, legendMax)}</span>
    </div>
  );

  return (
    <div
      className={cx("pql-variant", "pql-linked", compact && "is-compact")}
      onMouseMove={onMouseMove}
      onMouseLeave={onMouseLeave}
      onFocus={hover.handlers.onFocus}
      onBlur={hover.handlers.onBlur}
      onClick={onClick}
    >
      {compact ? (
        <div className="pql-linked__strip-head">
          <span className="pql-linked__hint">
            Rails are where you are in the file; rows are what this page holds. Click a node to open its page.
          </span>
          {legend}
        </div>
      ) : (
        <>
          <ControlRow controls={controls} leafWord={leafWord} legend={legend}>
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
          <p className="pql-caption">
            The picture is this page's address. The compressed rows above the line are
            the layers you came through — every sibling drawn, the one you are in lit
            — and the rows below are what this page holds, split by bytes. Click any
            node to open its page; hover to light the same node in the Outline and the
            ledger below.
          </p>
        </>
      )}

      <div className="pql-icicle-wrap">
        <div className="pql-ic-gutter" aria-hidden="true">
          {rails.map((rail, index) => (
            <span key={`rail:${index}`} className="is-rail" style={{ height: RAIL }}>
              {plural(rail.current.kind)}
            </span>
          ))}
          {rowKinds.map((kind, row) => (
            <span key={`row:${row}`} style={{ height: ROW }}>{kind}</span>
          ))}
        </div>
        <div
          ref={ref}
          className="pql-icicle"
          style={{ height: rails.length * RAIL + rowCount * ROW }}
        >
          {rails.map((rail, railIndex) => {
            const total = rail.siblings.reduce((sum, sibling) => sum + sibling.bytes, 0);
            let cursor = 0;
            return rail.siblings.map((sibling) => {
              const w = total > 0 ? (sibling.bytes / total) * 100 : 0;
              const x = cursor;
              cursor += w;
              const pixels = (w / 100) * width;
              if (pixels < 0.75) return null;
              const fill = railFill(sibling);
              const current = isCurrent(rail, sibling);
              return (
                <button
                  key={sibling.id}
                  type="button"
                  className={cx(
                    "pql-ic-node",
                    "is-rail",
                    current ? "is-current" : "is-dim",
                    sibling.bin && "is-bin",
                    !fill && "is-empty",
                    hoverId === sibling.id && "is-hover",
                  )}
                  data-node={sibling.id}
                  style={{
                    left: `${x}%`,
                    width: `calc(${w}% - 1px)`,
                    top: railIndex * RAIL,
                    height: RAIL - 2,
                    lineHeight: `${RAIL - 2}px`,
                    background: fill?.background,
                    color: fill?.ink,
                  }}
                  title={sibling.name}
                  aria-current={current ? "location" : undefined}
                >
                  {pixels >= LABEL_PX ? sibling.short : ""}
                </button>
              );
            });
          })}
          {rails.length > 0 && (
            <div className="pql-linked__line" style={{ top: rails.length * RAIL - 1 }} aria-hidden="true" />
          )}
          {placed.map((item) => {
            const pixels = (item.w / 100) * width;
            const isFocusRow = item.row === 0;
            const fill = isFocusRow ? null : rowFill(item.node);
            return (
              <button
                key={item.node.id}
                type="button"
                className={cx(
                  "pql-ic-node",
                  isFocusRow && "is-root",
                  item.node.bin && "is-bin",
                  !isFocusRow && !fill && "is-empty",
                  !isFocusRow && "is-zoomable",
                  hoverId === item.node.id && "is-hover",
                )}
                data-node={item.node.id}
                style={{
                  left: `${item.x}%`,
                  width: `calc(${item.w}% - 1px)`,
                  top: rails.length * RAIL + item.row * ROW,
                  height: ROW - 4,
                  lineHeight: `${ROW - 4}px`,
                  background: fill?.background,
                  color: fill?.ink,
                }}
                title={item.node.name}
              >
                {isFocusRow
                  ? `${item.node.label} · ${formats.bytes(item.node.bytes)} · ${formats.number(item.node.fileCount)} ${leafWord.toLowerCase()}`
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

      {tipEntry && hover.tip && (
        <LakeTip node={tipEntry.node} x={hover.tip.x} y={hover.tip.y} formats={formats} />
      )}
    </div>
  );
}
