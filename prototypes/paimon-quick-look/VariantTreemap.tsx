// PROTOTYPE / THROWAWAY. Variant A — Treemap: the whole data side as nested
// area, partition ⊃ bucket ⊃ data file, area by bytes and fill by the chosen
// load. One glance answers "where is the data" by size and "how loaded is
// each piece" by colour. Browser Mock only.

import { useMemo, useRef } from "react";
import { cx } from "../../src/shared/classNames";
import {
  METRIC_LABEL,
  filesOf,
  loadOf,
  maxLoad,
  rampStep,
  type QuickLookBucket,
  type QuickLookFile,
  type QuickLookPartition,
} from "./quickLookModel";
import {
  ControlRow,
  HoverTip,
  LineageRibbon,
  RampLegend,
  SelectionStrip,
  TableTwin,
  stepClass,
  useElementWidth,
  useHoverTip,
  useSelectClick,
  type VariantProps,
} from "./quickLookShared";
import { QuickLookLedger } from "./VariantLedger";

const HEIGHT = 460;
const GAP = 2;
const HEADER = 16;

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface Weighted<T> {
  item: T;
  weight: number;
}

/** Squarified treemap (Bruls, Huizing, van Wijk): rows of near-square tiles. */
function squarify<T>(items: ReadonlyArray<Weighted<T>>, rect: Rect): Array<{ item: T; rect: Rect }> {
  const out: Array<{ item: T; rect: Rect }> = [];
  const positive = items.filter((entry) => entry.weight > 0).sort((a, b) => b.weight - a.weight);
  const total = positive.reduce((sum, entry) => sum + entry.weight, 0);
  if (total <= 0 || rect.w <= 0 || rect.h <= 0) return out;
  const scale = (rect.w * rect.h) / total;
  let free: Rect = { ...rect };
  let row: Array<{ item: T; area: number }> = [];

  const worst = (areas: number[], side: number) => {
    const sum = areas.reduce((a, b) => a + b, 0);
    const max = Math.max(...areas);
    const min = Math.min(...areas);
    return Math.max((side * side * max) / (sum * sum), (sum * sum) / (side * side * min));
  };
  const flush = () => {
    const sum = row.reduce((a, entry) => a + entry.area, 0);
    if (free.w >= free.h) {
      const width = sum / Math.max(free.h, 1e-6);
      let y = free.y;
      for (const entry of row) {
        const h = entry.area / Math.max(width, 1e-6);
        out.push({ item: entry.item, rect: { x: free.x, y, w: width, h } });
        y += h;
      }
      free = { x: free.x + width, y: free.y, w: free.w - width, h: free.h };
    } else {
      const height = sum / Math.max(free.w, 1e-6);
      let x = free.x;
      for (const entry of row) {
        const w = entry.area / Math.max(height, 1e-6);
        out.push({ item: entry.item, rect: { x, y: free.y, w, h: height } });
        x += w;
      }
      free = { x: free.x, y: free.y + height, w: free.w, h: free.h - height };
    }
  };

  for (const entry of positive) {
    const area = entry.weight * scale;
    const side = Math.min(free.w, free.h);
    const areas = row.map((r) => r.area);
    if (row.length === 0 || worst([...areas, area], side) <= worst(areas, side)) {
      row.push({ item: entry.item, area });
    } else {
      flush();
      row = [{ item: entry.item, area }];
    }
  }
  if (row.length > 0) flush();
  return out;
}

function inset(rect: Rect, top: number, sides: number): Rect {
  return {
    x: sides,
    y: top,
    w: Math.max(0, rect.w - sides * 2),
    h: Math.max(0, rect.h - top - sides),
  };
}

function rectStyle(rect: Rect) {
  return { left: rect.x, top: rect.y, width: Math.max(0, rect.w - GAP), height: Math.max(0, rect.h - GAP) };
}

interface PartitionTile {
  partition: QuickLookPartition;
  rect: Rect;
  buckets: Array<{ bucket: QuickLookBucket; rect: Rect; files: Array<{ file: QuickLookFile; rect: Rect }> }>;
}

export function VariantTreemap({ table, controls, formats }: VariantProps) {
  const { metric, scale } = controls;
  const ref = useRef<HTMLDivElement>(null);
  const width = useElementWidth(ref, 960);
  const files = useMemo(() => filesOf(table), [table]);
  const fileMax = maxLoad(files, metric);
  const hover = useHoverTip();
  const select = useSelectClick(controls);

  const tiles = useMemo<PartitionTile[]>(() => {
    const outer: Rect = { x: GAP, y: GAP, w: width - GAP, h: HEIGHT - GAP };
    return squarify(
      table.partitions.map((partition) => ({ item: partition, weight: partition.bytes })),
      outer,
    ).map(({ item: partition, rect }) => {
      const showHeader = rect.h - GAP >= 30;
      const innerRect = inset(rectStyleRect(rect), showHeader ? HEADER : GAP, GAP);
      const buckets = squarify(
        partition.buckets.map((bucket) => ({ item: bucket, weight: bucket.bytes })),
        innerRect,
      ).map(({ item: bucket, rect: bucketRect }) => ({
        bucket,
        rect: bucketRect,
        files: squarify(
          bucket.files.map((file) => ({ item: file, weight: file.bytes })),
          inset(rectStyleRect(bucketRect), GAP, GAP),
        ).map(({ item: file, rect: fileRect }) => ({ file, rect: fileRect })),
      }));
      return { partition, rect, buckets };
    });
  }, [table, width]);

  return (
    <div className="pql-variant" {...hover.handlers} onClick={select}>
      <ControlRow
        controls={controls}
        legend={(
          <RampLegend
            max={fileMax}
            metric={metric}
            scale={scale}
            formats={formats}
            population="data file"
          />
        )}
      />
      <LineageRibbon table={table} controls={controls} formats={formats} />
      <p className="pql-caption">
        Area is each data file's bytes, nested partition › bucket › file; the whole
        picture is {formats.bytes(table.data.bytes)} across {formats.number(table.data.fileCount)} active
        files. Fill is {METRIC_LABEL[metric].toLowerCase()} per file.
      </p>
      <div ref={ref} className="pql-treemap" style={{ height: HEIGHT }}>
        {tiles.map(({ partition, rect, buckets }) => {
          const showHeader = rect.h - GAP >= 30;
          const labelWidth = rect.w - GAP;
          return (
            <div
              key={partition.id}
              className={cx("pql-tm-partition", controls.selectedId === partition.id && "is-selected")}
              data-node={partition.id}
              style={rectStyle(rect)}
            >
              {showHeader && labelWidth >= 36 && (
                <span className="pql-tm-label">
                  {labelWidth >= 96 ? partition.label : partition.value.slice(-5)}
                </span>
              )}
              {buckets.map(({ bucket, rect: bucketRect, files: fileTiles }) => (
                <div
                  key={bucket.id}
                  className={cx("pql-tm-bucket", controls.selectedId === bucket.id && "is-selected")}
                  data-node={bucket.id}
                  style={rectStyle(bucketRect)}
                >
                  {bucketRect.w - GAP >= 26 && bucketRect.h - GAP >= 22 && (
                    <span className="pql-tm-bucket-label">b{bucket.bucketId}</span>
                  )}
                  {fileTiles.map(({ file, rect: fileRect }) => (
                    <button
                      key={file.id}
                      type="button"
                      className={cx(
                        "pql-tm-file",
                        stepClass(rampStep(loadOf(file, metric), fileMax, scale)),
                        file.deletionVector && "is-dv",
                        controls.selectedId === file.id && "is-selected",
                      )}
                      data-node={file.id}
                      style={rectStyle(fileRect)}
                      aria-label={`${file.name}, level ${file.level}, ${formats.bytes(file.bytes)}`}
                    />
                  ))}
                </div>
              ))}
            </div>
          );
        })}
      </div>
      <SelectionStrip table={table} controls={controls} formats={formats} />
      <HoverTip tip={hover.tip} table={table} formats={formats} />
      <TableTwin>
        <QuickLookLedger table={table} controls={controls} formats={formats} compact />
      </TableTwin>
    </div>
  );
}

/** The box a tile's children lay out in: its drawn size, origin at its corner. */
function rectStyleRect(rect: Rect): Rect {
  return { x: 0, y: 0, w: Math.max(0, rect.w - GAP), h: Math.max(0, rect.h - GAP) };
}
