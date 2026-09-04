// PROTOTYPE / THROWAWAY. Variant D — Heat ledger: the structure as an
// expandable tree ledger, load carried by a ramp swatch and a share bar on
// every row. No new chart form; the honest baseline the other variants must
// beat, and the table twin every other variant folds open. Browser Mock only.

import { useMemo, useState, type CSSProperties, type MouseEvent } from "react";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { cx } from "../../src/shared/classNames";
import {
  childrenOf,
  formatLoad,
  indexNodes,
  loadOf,
  rampStep,
  type Load,
  type LoadMetric,
  type QuickLookNode,
} from "./quickLookModel";
import {
  ControlRow,
  HoverTip,
  RampLegend,
  SelectionStrip,
  stepClass,
  useHoverTip,
  useSelectClick,
  type VariantProps,
} from "./quickLookShared";

type SortKey = "name" | "deletes" | LoadMetric;

interface SortState {
  key: SortKey;
  descending: boolean;
}

type LedgerRow =
  | { kind: "group"; title: string; load: Load }
  | {
      kind: "node";
      node: QuickLookNode;
      depth: number;
      whole: Load;
      hasChildren: boolean;
      expanded: boolean;
      metadata: boolean;
    };

const COLUMNS: ReadonlyArray<{ key: SortKey; label: string }> = [
  { key: "files", label: "Files" },
  { key: "bytes", label: "Bytes" },
  { key: "records", label: "Records" },
  { key: "deletes", label: "Deletes" },
];

function titleOf(node: QuickLookNode): string {
  switch (node.kind) {
    case "partition":
      return node.label;
    case "bucket":
      return `bucket ${node.bucketId}`;
    case "manifestList":
      return `${node.role} manifest list`;
    default:
      return node.name;
  }
}

function kindOf(node: QuickLookNode): string {
  switch (node.kind) {
    case "partition":
      return `${node.buckets.length} buckets`;
    case "bucket":
      return node.minLevel === node.maxLevel
        ? `L${node.minLevel}`
        : `L${node.minLevel}–L${node.maxLevel}`;
    case "file":
      return `L${node.level}${node.deletionVector ? " · DV" : ""}`;
    case "manifestList":
      return `${node.manifests.length} manifests`;
    case "manifest":
      return `${node.role} · ${node.entries} entries`;
    case "indexFile":
      return "deletion vectors";
    case "artifact":
      return node.role === "indexManifest" ? "index manifest" : node.role;
  }
}

function sortValue(node: QuickLookNode, key: SortKey): number | string {
  if (key === "name") return titleOf(node);
  if (key === "deletes") return node.deleteRecords;
  return loadOf(node, key);
}

export function QuickLookLedger({
  table,
  controls,
  formats,
  compact = false,
}: VariantProps & { compact?: boolean }) {
  const { metric, scale } = controls;
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() => new Set());
  const [sort, setSort] = useState<SortState>({ key: "bytes", descending: true });

  // A swatch reads against its own kind: a partition among partitions, a file
  // among files. The same rule every other variant uses per level.
  const maxByKind = useMemo(() => {
    const max = new Map<QuickLookNode["kind"], number>();
    for (const node of indexNodes(table).values()) {
      max.set(node.kind, Math.max(max.get(node.kind) ?? 0, loadOf(node, metric)));
    }
    return max;
  }, [table, metric]);

  const rows = useMemo(() => {
    const sorted = (nodes: readonly QuickLookNode[]) => [...nodes].sort((a, b) => {
      const va = sortValue(a, sort.key);
      const vb = sortValue(b, sort.key);
      const order = typeof va === "string" || typeof vb === "string"
        ? String(va).localeCompare(String(vb))
        : va - vb;
      return sort.descending ? -order : order;
    });
    const out: LedgerRow[] = [];
    const visit = (node: QuickLookNode, depth: number, whole: Load, metadata: boolean) => {
      const kids = childrenOf(node);
      const isOpen = expanded.has(node.id);
      out.push({ kind: "node", node, depth, whole, hasChildren: kids.length > 0, expanded: isOpen, metadata });
      if (isOpen) for (const kid of sorted(kids)) visit(kid, depth + 1, node, metadata);
    };
    out.push({ kind: "group", title: "Metadata lineage", load: table.metadata });
    visit(table.snapshot, 0, table.metadata, true);
    visit(table.schema, 0, table.metadata, true);
    for (const list of table.manifestLists) visit(list, 0, table.metadata, true);
    if (table.indexManifest) visit(table.indexManifest, 0, table.metadata, true);
    out.push({ kind: "group", title: "Data", load: table.data });
    for (const partition of sorted(table.partitions)) visit(partition, 0, table.data, false);
    return out;
  }, [table, expanded, sort]);

  const toggle = (id: string, event: MouseEvent<HTMLButtonElement>) => {
    // Expanding is not selecting; keep the delegated click from pinning the row.
    event.stopPropagation();
    setExpanded((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };
  const sortBy = (key: SortKey) => setSort((current) =>
    current.key === key
      ? { key, descending: !current.descending }
      : { key, descending: key !== "name" });
  const arrow = (key: SortKey) => sort.key === key ? (sort.descending ? " ↓" : " ↑") : "";

  return (
    <div className={cx("pql-ledger-scroll", compact && "is-compact")}>
      <table className="pql-ledger">
        <colgroup>
          <col className="pql-ledger__col-name" />
          {COLUMNS.map((column) => <col key={column.key} className="pql-ledger__col-number" />)}
          <col className="pql-ledger__col-share" />
        </colgroup>
        <thead>
          <tr>
            <th scope="col">
              <button type="button" className={cx(sort.key === "name" && "is-active")} onClick={() => sortBy("name")}>
                Node{arrow("name")}
              </button>
            </th>
            {COLUMNS.map((column) => (
              <th key={column.key} scope="col" className="is-number">
                <button type="button" className={cx(sort.key === column.key && "is-active")} onClick={() => sortBy(column.key)}>
                  {column.label}{arrow(column.key)}
                </button>
              </th>
            ))}
            <th scope="col" className="pql-ledger__share">Share of parent</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => {
            if (row.kind === "group") {
              return (
                <tr key={`group:${row.title}`} className="pql-ledger__group">
                  <td>{row.title}</td>
                  <td className="is-number">{formats.number(row.load.fileCount)}</td>
                  <td className="is-number">{formats.bytes(row.load.bytes)}</td>
                  <td className="is-number">{row.load.records > 0 ? formats.number(row.load.records) : "—"}</td>
                  <td className="is-number">{row.load.deleteRecords > 0 ? formats.number(row.load.deleteRecords) : "—"}</td>
                  <td />
                </tr>
              );
            }
            const { node } = row;
            const value = loadOf(node, metric);
            const wholeValue = loadOf(row.whole, metric);
            const share = wholeValue > 0 ? value / wholeValue : null;
            const step = rampStep(value, maxByKind.get(node.kind) ?? 0, scale);
            const selected = controls.selectedId === node.id;
            const title = titleOf(node);
            return (
              <tr
                key={node.id}
                className={cx("pql-ledger__row", selected && "is-selected")}
                data-node={node.id}
              >
                <td>
                  <div className="pql-ledger__name" style={{ paddingInlineStart: row.depth * 18 }}>
                    {row.hasChildren ? (
                      <button
                        type="button"
                        className={cx("pql-ledger__toggle", row.expanded && "is-open")}
                        aria-expanded={row.expanded}
                        aria-label={`${row.expanded ? "Collapse" : "Expand"} ${title}`}
                        onClick={(event) => toggle(node.id, event)}
                      >
                        <WorkbenchIcon name="chevron" />
                      </button>
                    ) : (
                      <span className="pql-ledger__toggle is-leaf" />
                    )}
                    <i className={cx("pql-swatch", stepClass(step))} aria-hidden="true" />
                    <button type="button" className="pql-ledger__title" title={title}>
                      {title}
                    </button>
                    <span className="pql-ledger__kind">{kindOf(node)}</span>
                  </div>
                </td>
                <td className="is-number">{row.metadata && node.kind !== "manifest" ? "—" : formats.number(node.kind === "manifest" ? node.entries : node.fileCount)}</td>
                <td className="is-number">{formats.bytes(node.bytes)}</td>
                <td className="is-number">{row.metadata ? "—" : formats.number(node.records)}</td>
                <td className="is-number">{node.deleteRecords > 0 ? formats.number(node.deleteRecords) : "—"}</td>
                <td className="pql-ledger__share">
                  {share !== null && (
                    <>
                      <span
                        className="pql-share"
                        style={{ "--share": `${Math.min(100, share * 100)}%` } as CSSProperties}
                        aria-hidden="true"
                      >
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

export function VariantLedger({ table, controls, formats }: VariantProps) {
  const hover = useHoverTip();
  const select = useSelectClick(controls);
  const maxPartition = Math.max(0, ...table.partitions.map((partition) => loadOf(partition, controls.metric)));
  return (
    <div className="pql-variant" {...hover.handlers} onClick={select}>
      <ControlRow
        controls={controls}
        legend={(
          <RampLegend
            max={maxPartition}
            metric={controls.metric}
            scale={controls.scale}
            formats={formats}
            population="node, among its own kind"
          />
        )}
      />
      <p className="pql-caption">
        Every row is one node of the bound revision. The swatch reads the row's load
        against the largest node of its kind; the bar is its share of the parent row.
        Sort a column to reorder siblings; expand to descend.
      </p>
      <QuickLookLedger table={table} controls={controls} formats={formats} />
      <SelectionStrip table={table} controls={controls} formats={formats} />
      <HoverTip tip={hover.tip} table={table} formats={formats} />
    </div>
  );
}
