// SUPERSEDED — NOT RENDERED BY THE PROTOTYPE. This is round one's variant B,
// the Paimon-only partition × bucket matrix. `LakeMatrix.tsx` replaced it in
// round five (every target kind, native or classified axes, continuous
// palette), and nothing imports this file any more. It is kept only as the
// frame the comparison was made from; read LakeMatrix for what the design
// actually is, and do not port from here.

// PROTOTYPE / THROWAWAY. Variant B — Heat matrix: partitions down, buckets
// across, one cell per bucket coordinate on a single global scale, with
// marginal totals on both edges. Skew is the story: a hot bucket is a dark
// column, a backfilled day is a dark row. Browser Mock only.

import { Fragment, useMemo, type CSSProperties } from "react";
import { cx } from "../../src/shared/classNames";
import {
  bucketsOf,
  emptyLoad,
  formatLoad,
  loadOf,
  maxLoad,
  rampStep,
  type Load,
} from "./quickLookModel";
import {
  ControlRow,
  HoverTip,
  LineageRibbon,
  RampLegend,
  SelectionStrip,
  TableTwin,
  stepClass,
  useHoverTip,
  useSelectClick,
  type VariantProps,
} from "./quickLookShared";
import { QuickLookLedger } from "./VariantLedger";

function percent(value: number, max: number): string {
  return `${max > 0 ? Math.max(0, Math.min(100, (value / max) * 100)) : 0}%`;
}

export function VariantMatrix({ table, controls, formats }: VariantProps) {
  const { metric, scale } = controls;
  const buckets = useMemo(() => bucketsOf(table), [table]);
  const cellMax = maxLoad(buckets, metric);
  const partitionMax = maxLoad(table.partitions, metric);
  const bucketTotals = useMemo(() => {
    const totals: Load[] = Array.from({ length: table.bucketCount }, () => emptyLoad());
    for (const bucket of buckets) {
      const total = totals[bucket.bucketId];
      total.bytes += bucket.bytes;
      total.records += bucket.records;
      total.deleteRecords += bucket.deleteRecords;
      total.fileCount += bucket.fileCount;
    }
    return totals;
  }, [buckets, table.bucketCount]);
  const bucketTotalMax = maxLoad(bucketTotals, metric);
  const columns = Array.from({ length: table.bucketCount }, (_, index) => index);
  const hover = useHoverTip();
  const select = useSelectClick(controls);
  const gridStyle: CSSProperties = {
    gridTemplateColumns: `minmax(112px, 150px) repeat(${table.bucketCount}, minmax(26px, 1fr)) minmax(120px, 160px)`,
  };

  return (
    <div className="pql-variant" {...hover.handlers} onClick={select}>
      <ControlRow
        controls={controls}
        legend={(
          <RampLegend
            max={cellMax}
            metric={metric}
            scale={scale}
            formats={formats}
            population="bucket coordinate"
          />
        )}
      />
      <LineageRibbon table={table} controls={controls} formats={formats} />
      <p className="pql-caption">
        One cell per bucket coordinate, all on one scale, so a dark column is a hot
        bucket and a dark row is a heavy partition. Dots count the files in a cell;
        a corner mark says a deletion vector is attached. Margins total each edge.
      </p>
      <div className="pql-matrix" style={gridStyle} role="grid" aria-label="Partition by bucket load matrix">
        <div className="pql-mx-corner" role="presentation">
          <span>{table.partitionKey} ↓</span>
          <span>bucket →</span>
        </div>
        {columns.map((bucketId) => (
          <div key={bucketId} className="pql-mx-head" role="columnheader">b{bucketId}</div>
        ))}
        <div className="pql-mx-head is-margin" role="columnheader">Σ partition</div>

        {table.partitions.map((partition) => (
          <Fragment key={partition.id}>
            <button
              type="button"
              className={cx("pql-mx-rowhead", controls.selectedId === partition.id && "is-selected")}
              data-node={partition.id}
              role="rowheader"
            >
              {partition.label}
            </button>
            {columns.map((bucketId) => {
              const bucket = partition.buckets.find((item) => item.bucketId === bucketId);
              if (!bucket) {
                return (
                  <div
                    key={bucketId}
                    className="pql-mx-cell is-empty"
                    role="gridcell"
                    aria-label={`${partition.label} bucket ${bucketId}: no active files`}
                  />
                );
              }
              const value = loadOf(bucket, metric);
              return (
                <button
                  key={bucketId}
                  type="button"
                  role="gridcell"
                  className={cx(
                    "pql-mx-cell",
                    stepClass(rampStep(value, cellMax, scale)),
                    bucket.files.some((file) => file.deletionVector) && "is-dv",
                    controls.selectedId === bucket.id && "is-selected",
                  )}
                  data-node={bucket.id}
                  aria-label={`${partition.label} bucket ${bucketId}: ${formatLoad(formats, metric, value)}`}
                >
                  <span className="pql-mx-dots" aria-hidden="true">
                    {Array.from({ length: Math.min(6, bucket.fileCount) }, (_, index) => <i key={index} />)}
                    {bucket.fileCount > 6 && <b>+</b>}
                  </span>
                </button>
              );
            })}
            <div className="pql-mx-margin" role="gridcell">
              <span className="pql-bar" aria-hidden="true">
                <i style={{ width: percent(loadOf(partition, metric), partitionMax) }} />
              </span>
              <small>{formatLoad(formats, metric, loadOf(partition, metric))}</small>
            </div>
          </Fragment>
        ))}

        <div className="pql-mx-head is-margin" role="rowheader">Σ bucket</div>
        {bucketTotals.map((total, bucketId) => (
          <div key={bucketId} className="pql-mx-margin is-column" role="gridcell">
            <span className="pql-bar is-vertical" aria-hidden="true">
              <i style={{ height: percent(loadOf(total, metric), bucketTotalMax) }} />
            </span>
            <small>{formatLoad(formats, metric, loadOf(total, metric))}</small>
          </div>
        ))}
        <div className="pql-mx-total" role="gridcell">
          <small>Table</small>
          <strong>{formatLoad(formats, metric, loadOf(table.data, metric))}</strong>
        </div>
      </div>
      <SelectionStrip table={table} controls={controls} formats={formats} />
      <HoverTip tip={hover.tip} table={table} formats={formats} />
      <TableTwin>
        <QuickLookLedger table={table} controls={controls} formats={formats} compact />
      </TableTwin>
    </div>
  );
}
