// SUPERSEDED — NOT RENDERED BY THE PROTOTYPE. This is round one's variant C,
// the six-step Paimon-only icicle the owner selected. `LakeIcicle.tsx` replaced
// it in round two (continuous palettes, folded ranges, zoom) and round three
// (all eight target kinds), and nothing imports this file any more. It is kept
// only as the frame the choice was made from; read LakeIcicle for what the
// design actually is, and do not port from here.

// PROTOTYPE / THROWAWAY. Variant C — Icicle: containment as stacked layers,
// table over partitions over buckets over files, every layer the same width
// split by bytes. Depth of structure and where the bytes sit read together;
// a click zooms into a subtree the way a flame graph does. Browser Mock only.

import { useMemo, useRef, useState } from "react";
import { cx } from "../../src/shared/classNames";
import {
  METRIC_LABEL,
  bucketsOf,
  filesOf,
  loadOf,
  maxLoad,
  rampStep,
  type QuickLookIndexFile,
  type QuickLookManifest,
  type QuickLookTable,
} from "./quickLookModel";
import {
  ControlRow,
  HoverTip,
  RampLegend,
  SelectionStrip,
  TableTwin,
  stepClass,
  useElementWidth,
  useHoverTip,
  useSelectClick,
  type QuickLookControls,
  type VariantProps,
} from "./quickLookShared";
import { QuickLookLedger } from "./VariantLedger";

const LAYER = 38;
const LAYER_LABELS = ["Table", "Partition", "Bucket", "Data file"];

interface IcicleNode {
  id: string;
  label: string;
  bytes: number;
  step: number;
  root: boolean;
  children: IcicleNode[];
}

interface Placed {
  node: IcicleNode;
  depth: number;
  x: number;
  w: number;
}

function buildDataTree(table: QuickLookTable, controls: QuickLookControls): IcicleNode {
  const { metric, scale } = controls;
  const partitionMax = maxLoad(table.partitions, metric);
  const bucketMax = maxLoad(bucketsOf(table), metric);
  const fileMax = maxLoad(filesOf(table), metric);
  return {
    id: "table",
    label: `${table.name} · ${table.partitions.length} partitions`,
    bytes: table.data.bytes,
    step: 0,
    root: true,
    children: table.partitions.map((partition) => ({
      id: partition.id,
      label: partition.label,
      bytes: partition.bytes,
      step: rampStep(loadOf(partition, metric), partitionMax, scale),
      root: false,
      children: partition.buckets.map((bucket) => ({
        id: bucket.id,
        label: `b${bucket.bucketId} · ${bucket.fileCount} files`,
        bytes: bucket.bytes,
        step: rampStep(loadOf(bucket, metric), bucketMax, scale),
        root: false,
        children: bucket.files.map((file) => ({
          id: file.id,
          label: `L${file.level}${file.deletionVector ? " · DV" : ""}`,
          bytes: file.bytes,
          step: rampStep(loadOf(file, metric), fileMax, scale),
          root: false,
          children: [],
        })),
      })),
    })),
  };
}

function place(node: IcicleNode, x: number, w: number, depth: number, out: Placed[]) {
  out.push({ node, depth, x, w });
  const total = node.children.reduce((sum, child) => sum + child.bytes, 0);
  let cursor = x;
  for (const child of node.children) {
    const width = total > 0 ? (w * child.bytes) / total : 0;
    place(child, cursor, width, depth + 1, out);
    cursor += width;
  }
}

function pathTo(node: IcicleNode, id: string, trail: IcicleNode[] = []): IcicleNode[] | null {
  const next = [...trail, node];
  if (node.id === id) return next;
  for (const child of node.children) {
    const found = pathTo(child, id, next);
    if (found) return found;
  }
  return null;
}

export function VariantIcicle({ table, controls, formats }: VariantProps) {
  const { metric, scale } = controls;
  const ref = useRef<HTMLDivElement>(null);
  const width = useElementWidth(ref, 900);
  const [focusId, setFocusId] = useState<string>("table");
  const tree = useMemo(() => buildDataTree(table, controls), [table, controls]);
  const path = pathTo(tree, focusId) ?? [tree];
  const focus = path[path.length - 1];
  const placed = useMemo(() => {
    const out: Placed[] = [];
    place(focus, 0, 100, 0, out);
    return out;
  }, [focus]);
  const depthCount = Math.max(...placed.map((item) => item.depth)) + 1;
  const startDepth = path.length - 1;
  const hover = useHoverTip();
  const select = useSelectClick(controls);
  const fileMax = maxLoad(filesOf(table), metric);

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
            population="node, among its own layer"
          />
        )}
      />
      <MetadataFacet table={table} controls={controls} formats={formats} />
      <p className="pql-caption">
        Each layer is the layer above split by bytes, so width is share of the
        parent and the stack is containment. Fill is {METRIC_LABEL[metric].toLowerCase()},
        each layer against its own largest member. Click a node with children to zoom.
      </p>
      <nav className="pql-ic-crumbs" aria-label="Icicle focus">
        {path.map((node, index) => (
          <span key={node.id} className="pql-ic-crumbs__item">
            {index > 0 && <span aria-hidden="true">›</span>}
            <button
              type="button"
              onClick={(event) => {
                event.stopPropagation();
                setFocusId(node.id);
              }}
              aria-current={index === path.length - 1 ? "location" : undefined}
            >
              {node.root ? table.name : node.label}
            </button>
          </span>
        ))}
        <span className="pql-ic-crumbs__bytes">{formats.bytes(focus.bytes)}</span>
      </nav>
      <div className="pql-icicle-wrap">
        <div className="pql-ic-gutter" aria-hidden="true">
          {Array.from({ length: depthCount }, (_, index) => (
            <span key={index}>{LAYER_LABELS[startDepth + index] ?? ""}</span>
          ))}
        </div>
        <div ref={ref} className="pql-icicle" style={{ height: depthCount * LAYER }}>
          {placed.map(({ node, depth, x, w }) => {
            const pixels = (w / 100) * width;
            if (pixels < 0.75) return null;
            const zoomable = node.children.length > 0 && node.id !== focus.id;
            return (
              <button
                key={node.id}
                type="button"
                className={cx(
                  "pql-ic-node",
                  node.root ? "is-root" : stepClass(node.step),
                  controls.selectedId === node.id && "is-selected",
                )}
                data-node={node.root ? undefined : node.id}
                style={{ left: `${x}%`, width: `calc(${w}% - 1px)`, top: depth * LAYER }}
                title={node.root ? undefined : node.label}
                onClick={zoomable ? () => setFocusId(node.id) : undefined}
              >
                {pixels >= 56 ? node.label : pixels >= 22 && !node.root ? node.label.slice(0, 2) : ""}
              </button>
            );
          })}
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

/**
 * The metadata lineage as its own small facet. Heads are equal-width because
 * they are structure, not size; only the members under a head are split by
 * bytes, and they are coloured by bytes among all members — a scale that has
 * nothing to do with the data ramp below, which the caption says.
 */
function MetadataFacet({ table, controls, formats }: VariantProps) {
  const members: Array<QuickLookManifest | QuickLookIndexFile> = [
    ...table.manifestLists.flatMap((list) => list.manifests),
    ...(table.indexManifest?.indexFiles ?? []),
  ];
  const memberMax = Math.max(0, ...members.map((member) => member.bytes));
  const heads = [
    { node: table.snapshot, title: table.snapshot.name, members: [] as Array<QuickLookManifest | QuickLookIndexFile> },
    { node: table.schema, title: table.schema.name, members: [] as Array<QuickLookManifest | QuickLookIndexFile> },
    ...table.manifestLists.map((list) => ({
      node: list,
      title: `${list.role} list · ${list.manifests.length}`,
      members: list.manifests as Array<QuickLookManifest | QuickLookIndexFile>,
    })),
    ...(table.indexManifest
      ? [{
          node: table.indexManifest,
          title: `index manifest · ${table.indexManifest.indexFiles.length}`,
          members: table.indexManifest.indexFiles as Array<QuickLookManifest | QuickLookIndexFile>,
        }]
      : []),
  ];
  return (
    <div className="pql-ic-meta">
      <p className="pql-caption">
        Metadata lineage · {formats.bytes(table.metadata.bytes)} in all. Heads are
        equal width (structure, not size); members split their head by bytes and are
        coloured by bytes among all members — not the data scale.
      </p>
      <div className="pql-ic-meta__row">
        {heads.map((head) => {
          const total = head.members.reduce((sum, member) => sum + member.bytes, 0);
          let cursor = 0;
          return (
            <div key={head.node.id} className="pql-ic-meta__artifact">
              <button
                type="button"
                className={cx("pql-ic-meta__head", controls.selectedId === head.node.id && "is-selected")}
                data-node={head.node.id}
                title={head.node.name}
              >
                {head.title}
              </button>
              <div className="pql-ic-meta__members">
                {head.members.map((member) => {
                  const w = total > 0 ? (member.bytes / total) * 100 : 0;
                  const x = cursor;
                  cursor += w;
                  return (
                    <button
                      key={member.id}
                      type="button"
                      className={cx(
                        "pql-ic-node",
                        stepClass(rampStep(member.bytes, memberMax, controls.scale)),
                        controls.selectedId === member.id && "is-selected",
                      )}
                      data-node={member.id}
                      style={{ left: `${x}%`, width: `calc(${w}% - 1px)`, top: 0 }}
                      title={member.name}
                    />
                  );
                })}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
