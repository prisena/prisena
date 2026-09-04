// PROTOTYPE / THROWAWAY. The mechanics every quick-look variant shares — the
// one filter row, the ramp legend, hover/focus readings, the pinned selection,
// the metadata lineage ribbon — so the variants can disagree only about the
// picture. Browser Mock only: no native bridge, decoder, source, or remote
// request.

import {
  useEffect,
  useMemo,
  useState,
  type FocusEvent,
  type MouseEvent,
  type ReactNode,
  type RefObject,
} from "react";
import type { Formatters } from "../../src/format";
import { WorkbenchIcon, type WorkbenchIconName } from "../../src/components/primitives/WorkbenchIcon";
import { cx } from "../../src/shared/classNames";
import {
  METRIC_LABEL,
  RAMP_STEPS,
  formatLoad,
  indexNodes,
  manifestsOf,
  partitionById,
  type LoadMetric,
  type LoadScale,
  type QuickLookNode,
  type QuickLookTable,
} from "./quickLookModel";

export interface QuickLookControls {
  metric: LoadMetric;
  scale: LoadScale;
  selectedId: string | null;
  onMetric(metric: LoadMetric): void;
  onScale(scale: LoadScale): void;
  onSelect(id: string | null): void;
}

export interface VariantProps {
  table: QuickLookTable;
  controls: QuickLookControls;
  formats: Formatters;
}

const METRICS: readonly LoadMetric[] = ["bytes", "records", "files"];
const SCALES: readonly LoadScale[] = ["linear", "sqrt"];
const SCALE_LABEL: Record<LoadScale, string> = { linear: "Linear", sqrt: "√" };

export function stepClass(step: number): string {
  return `pql-step-${Math.min(RAMP_STEPS, Math.max(0, step))}`;
}

export function Segmented<T extends string>({
  label,
  value,
  options,
  render,
  onChange,
}: {
  label: string;
  value: T;
  options: readonly T[];
  render(option: T): string;
  onChange(option: T): void;
}) {
  return (
    <div className="pql-segmented" role="group" aria-label={label}>
      <span className="pql-segmented__label">{label}</span>
      {options.map((option) => (
        <button
          key={option}
          type="button"
          className={option === value ? "is-active" : undefined}
          aria-pressed={option === value}
          onClick={() => onChange(option)}
        >
          {render(option)}
        </button>
      ))}
    </div>
  );
}

/** One filter row above the picture; every mark below re-reads against it. */
export function ControlRow({
  controls,
  legend,
  /**
   * What this format calls its countable leaf. "Data files" is right for a
   * table format and wrong for every single-file one, where the leaf is a
   * Page, a Stream or a Data block.
   */
  leafWord = METRIC_LABEL.files,
  children,
}: {
  controls: QuickLookControls;
  legend?: ReactNode;
  leafWord?: string;
  children?: ReactNode;
}) {
  return (
    <div className="pql-controls">
      <Segmented
        label="Colour by"
        value={controls.metric}
        options={METRICS}
        render={(metric) => (metric === "files" ? leafWord : METRIC_LABEL[metric])}
        onChange={controls.onMetric}
      />
      <Segmented
        label="Scale"
        value={controls.scale}
        options={SCALES}
        render={(scale) => SCALE_LABEL[scale]}
        onChange={controls.onScale}
      />
      {children}
      {legend && <div className="pql-controls__legend">{legend}</div>}
    </div>
  );
}

export function RampLegend({
  max,
  metric,
  scale,
  formats,
  population,
}: {
  max: number;
  metric: LoadMetric;
  scale: LoadScale;
  formats: Formatters;
  population: string;
}) {
  const steps = Array.from({ length: RAMP_STEPS }, (_, index) => index + 1);
  return (
    <div
      className="pql-legend"
      aria-label={`Colour scale: ${METRIC_LABEL[metric]} per ${population}`}
    >
      <span className="pql-legend__caption">
        {METRIC_LABEL[metric]} per {population}
        {scale === "sqrt" ? " · √" : ""}
      </span>
      <span className="pql-legend__min">0</span>
      <span className="pql-legend__ramp" aria-hidden="true">
        {steps.map((step) => <i key={step} className={stepClass(step)} />)}
      </span>
      <span className="pql-legend__max">{formatLoad(formats, metric, max)}</span>
    </div>
  );
}

// ---- hover and selection ------------------------------------------------------

export interface HoverTipState {
  id: string;
  x: number;
  y: number;
}

function nodeElement(target: EventTarget | null): HTMLElement | null {
  return target instanceof Element ? target.closest<HTMLElement>("[data-node]") : null;
}

/** Delegated hover: any descendant carrying `data-node` reads on hover/focus. */
export function useHoverTip() {
  const [tip, setTip] = useState<HoverTipState | null>(null);
  const handlers = useMemo(
    () => ({
      onMouseMove(event: MouseEvent<HTMLElement>) {
        const element = nodeElement(event.target);
        if (!element) {
          setTip(null);
          return;
        }
        setTip({ id: element.dataset.node ?? "", x: event.clientX, y: event.clientY });
      },
      onMouseLeave() {
        setTip(null);
      },
      onFocus(event: FocusEvent<HTMLElement>) {
        const element = nodeElement(event.target);
        if (!element) return;
        const rect = element.getBoundingClientRect();
        setTip({
          id: element.dataset.node ?? "",
          x: rect.left + Math.min(rect.width / 2, 120),
          y: rect.bottom,
        });
      },
      onBlur() {
        setTip(null);
      },
    }),
    [],
  );
  return { tip, handlers };
}

/** Delegated selection: a click on any `data-node` descendant pins it. */
export function useSelectClick(controls: QuickLookControls) {
  return (event: MouseEvent<HTMLElement>) => {
    const element = nodeElement(event.target);
    if (!element) return;
    controls.onSelect(element.dataset.node ?? null);
  };
}

export function useElementWidth(ref: RefObject<HTMLElement | null>, fallback: number): number {
  const [width, setWidth] = useState(fallback);
  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    const update = () => {
      const measured = element.getBoundingClientRect().width;
      if (measured > 0) setWidth(measured);
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, [ref]);
  return width;
}

export interface NodeDescription {
  kind: string;
  title: string;
  rows: Array<[string, string]>;
}

export function describeNode(
  node: QuickLookNode,
  table: QuickLookTable,
  formats: Formatters,
): NodeDescription {
  const share = (value: number, whole: number) =>
    whole > 0 ? `${formats.decimal((value / whole) * 100, 1)}%` : "—";
  const partitionLabel = (id: string) => partitionById(table, id)?.label ?? id;
  switch (node.kind) {
    case "partition":
      return {
        kind: "Partition",
        title: node.label,
        rows: [
          ["Buckets", formats.number(node.buckets.length)],
          ["Data files", formats.number(node.fileCount)],
          ["Bytes", formats.bytes(node.bytes)],
          ["Physical records", formats.number(node.records)],
          ["Delete records", formats.number(node.deleteRecords)],
          ["Share of table bytes", share(node.bytes, table.data.bytes)],
        ],
      };
    case "bucket":
      return {
        kind: "Bucket coordinate",
        title: `${partitionLabel(node.partitionId)} · bucket ${node.bucketId}`,
        rows: [
          ["Data files", formats.number(node.fileCount)],
          [
            "Levels",
            node.minLevel === node.maxLevel
              ? `L${node.minLevel}`
              : `L${node.minLevel}–L${node.maxLevel}`,
          ],
          ["Bytes", formats.bytes(node.bytes)],
          ["Physical records", formats.number(node.records)],
          ["Delete records", formats.number(node.deleteRecords)],
          ["Deletion vectors", formats.number(node.files.filter((file) => file.deletionVector).length)],
        ],
      };
    case "file":
      return {
        kind: "Data file",
        title: node.name,
        rows: [
          ["Where", `${partitionLabel(node.partitionId)} · bucket ${node.bucketId}`],
          ["Level", `L${node.level}`],
          ["Bytes", formats.bytes(node.bytes)],
          ["Physical records", formats.number(node.records)],
          [
            "Deletion vector",
            node.deletionVector
              ? `${formats.number(node.deletionVector.cardinality)} rows · ${formats.bytes(node.deletionVector.bytes)}`
              : "none",
          ],
          ["Write schema", `schema-${node.schemaId}`],
        ],
      };
    case "manifestList":
      return {
        kind: `Manifest list · ${node.role}`,
        title: node.name,
        rows: [
          ["Manifests", formats.number(node.manifests.length)],
          ["Entries", formats.number(node.manifests.reduce((sum, item) => sum + item.entries, 0))],
          ["Bytes", formats.bytes(node.bytes)],
        ],
      };
    case "manifest":
      return {
        kind: `Manifest · ${node.role}`,
        title: node.name,
        rows: [
          ["Entries", formats.number(node.entries)],
          ["Added files", formats.number(node.addedFiles)],
          ["Deleted files", formats.number(node.deletedFiles)],
          ["Bytes", formats.bytes(node.bytes)],
        ],
      };
    case "indexFile":
      return {
        kind: "Index file · deletion vectors",
        title: node.name,
        rows: [
          ["Where", `${partitionLabel(node.partitionId)} · bucket ${node.bucketId}`],
          ["Deleted rows", formats.number(node.cardinality)],
          ["Bytes", formats.bytes(node.bytes)],
        ],
      };
    case "artifact":
      return {
        kind: node.role === "snapshot"
          ? "Snapshot"
          : node.role === "schema"
            ? "Schema"
            : "Index manifest",
        title: node.name,
        rows: [
          ["Detail", node.detail],
          ["Bytes", formats.bytes(node.bytes)],
        ],
      };
  }
}

/** Which production Account a mark would drill into. */
export function routeFor(node: QuickLookNode): string {
  switch (node.kind) {
    case "partition":
    case "bucket":
      return "Physical layout";
    case "file":
      return "Data file membership";
    case "manifestList":
    case "manifest":
      return "Manifest occurrences";
    case "indexFile":
      return "Table indexes";
    case "artifact":
      return node.role === "snapshot"
        ? "Snapshot metadata"
        : node.role === "schema"
          ? "Bound schema"
          : "Table indexes";
  }
}

export function HoverTip({
  tip,
  table,
  formats,
}: {
  tip: HoverTipState | null;
  table: QuickLookTable;
  formats: Formatters;
}) {
  const nodes = useMemo(() => indexNodes(table), [table]);
  if (!tip) return null;
  const node = nodes.get(tip.id);
  if (!node) return null;
  const description = describeNode(node, table, formats);
  const flip = tip.x > window.innerWidth - 300;
  return (
    <div
      className="pql-tip"
      role="tooltip"
      style={{
        left: flip ? tip.x - 12 : tip.x + 14,
        top: tip.y + 14,
        transform: flip ? "translateX(-100%)" : undefined,
      }}
    >
      <span className="pql-tip__kind">{description.kind}</span>
      <strong>{description.title}</strong>
      <dl>
        {description.rows.map(([term, value]) => (
          <div key={term}>
            <dt>{term}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}

export function SelectionStrip({ table, controls, formats }: VariantProps) {
  const nodes = useMemo(() => indexNodes(table), [table]);
  const node = controls.selectedId ? nodes.get(controls.selectedId) : undefined;
  if (!node) {
    return (
      <p className="pql-selection is-empty">
        Click a mark to pin it here. Hover or focus shows the same reading.
      </p>
    );
  }
  const description = describeNode(node, table, formats);
  return (
    <div className="pql-selection" role="status">
      <span className="pql-tip__kind">{description.kind}</span>
      <strong>{description.title}</strong>
      <span className="pql-selection__facts">
        {description.rows.map(([term, value]) => (
          <span key={term}>
            <em>{term}</em> {value}
          </span>
        ))}
      </span>
      <button
        type="button"
        className="pql-selection__drill"
        title="Prototype: the drill is inert"
      >
        Open in {routeFor(node)}
        <WorkbenchIcon name="chevron" />
      </button>
      <button
        type="button"
        className="pql-selection__clear"
        aria-label="Clear selection"
        onClick={() => controls.onSelect(null)}
      >
        <WorkbenchIcon name="close" />
      </button>
    </div>
  );
}

// ---- metadata lineage ------------------------------------------------------------

function Chip({
  node,
  icon,
  title,
  subtitle,
  bar,
  compact = false,
  selected = false,
}: {
  node: QuickLookNode;
  icon?: WorkbenchIconName;
  title: string;
  subtitle?: string;
  bar?: number;
  compact?: boolean;
  selected?: boolean;
}) {
  return (
    <button
      type="button"
      className={cx("pql-chip", compact && "is-compact", selected && "is-selected")}
      data-node={node.id}
    >
      <span className="pql-chip__title">
        {icon && <WorkbenchIcon name={icon} />}
        {title}
      </span>
      {subtitle && <span className="pql-chip__sub">{subtitle}</span>}
      {bar !== undefined && (
        <span className="pql-chip__bar" aria-hidden="true">
          <i style={{ width: `${Math.max(4, bar * 100)}%` }} />
        </span>
      )}
    </button>
  );
}

/**
 * The metadata side, as structure with counts. Its bytes are three orders of
 * magnitude under the data side, so it never shares the data ramp: a facet
 * with its own scale is the honest answer to two measures that differ that much.
 */
export function LineageRibbon({
  table,
  controls,
  formats,
}: VariantProps) {
  const manifests = manifestsOf(table);
  const maxManifestBytes = Math.max(1, ...manifests.map((manifest) => manifest.bytes));
  const selected = (id: string) => controls.selectedId === id;
  return (
    <div className="pql-ribbon" aria-label="Metadata lineage">
      <div className="pql-ribbon__group">
        <Chip
          node={table.snapshot}
          icon="snapshot"
          title={table.snapshot.name}
          subtitle={`${table.commitKind} · ${formats.bytes(table.snapshot.bytes)}`}
          selected={selected(table.snapshot.id)}
        />
        <span className="pql-ribbon__arrow" aria-hidden="true">→</span>
        <Chip
          node={table.schema}
          icon="schema"
          title={table.schema.name}
          subtitle={`${table.fieldCount} fields · ${formats.bytes(table.schema.bytes)}`}
          selected={selected(table.schema.id)}
        />
      </div>
      {table.manifestLists.map((list) => (
        <div className="pql-ribbon__group" key={list.id}>
          <Chip
            node={list}
            icon="manifest"
            title={`${list.role} list`}
            subtitle={`${list.manifests.length} manifests · ${formats.bytes(list.bytes)}`}
            selected={selected(list.id)}
          />
          <span className="pql-ribbon__members">
            {list.manifests.map((manifest) => (
              <Chip
                key={manifest.id}
                node={manifest}
                compact
                title={`${manifest.entries} entries`}
                subtitle={manifest.deletedFiles > 0
                  ? `+${manifest.addedFiles} −${manifest.deletedFiles}`
                  : formats.bytes(manifest.bytes)}
                bar={manifest.bytes / maxManifestBytes}
                selected={selected(manifest.id)}
              />
            ))}
          </span>
        </div>
      ))}
      {table.indexManifest && (
        <div className="pql-ribbon__group">
          <Chip
            node={table.indexManifest}
            icon="range"
            title="index manifest"
            subtitle={`${table.indexManifest.indexFiles.length} DV index files · ${formats.bytes(table.indexManifest.bytes)}`}
            selected={selected(table.indexManifest.id)}
          />
        </div>
      )}
    </div>
  );
}

export function TableTwin({ children }: { children: ReactNode }) {
  return (
    <details className="pql-twin">
      <summary>As a table — the same readings without colour</summary>
      {children}
    </details>
  );
}
