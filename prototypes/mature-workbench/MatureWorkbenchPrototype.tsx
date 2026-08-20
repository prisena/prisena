// Three views of one proposed journey, switchable via ?variant=:
// can tabs-first inspection enter explicit comparison and evidence observation
// without losing format-native focus or rebinding Target-bound Plan evidence?
// PROTOTYPE ONLY: static mock evidence, in-memory layout, no Tauri bridge or persistence.

import {
  useCallback,
  useEffect,
  useState,
  type CSSProperties,
  type Dispatch,
  type DragEvent as ReactDragEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  type SetStateAction,
} from "react";
import {
  mockOverview,
  mockQueryResult,
  mockRowGroups,
} from "../../src/mockData";

type VariantKey = "A" | "B" | "C";
type Appearance = "light" | "dark";
type Density = "comfortable" | "compact";
type SourceId = "parquet" | "iceberg" | "postgres";
type PlanStage =
  | "logical.unoptimized"
  | "logical.optimized"
  | "physical.planned"
  | "physical.executed";
type PlanRepresentation = "map" | "profile" | "text";
type PlanLaneId = "read" | "exchange" | "finish";
type PlanNodeKind = "scan" | "filter" | "aggregate" | "exchange" | "project" | "sort" | "merge";
type ToolTab = "query" | "plan" | "results" | "batches";

const planStageOptions: Array<{ value: PlanStage; label: string }> = [
  { value: "logical.unoptimized", label: "Logical · input" },
  { value: "logical.optimized", label: "Logical · optimized" },
  { value: "physical.planned", label: "Physical · planned" },
  { value: "physical.executed", label: "Physical · executed" },
];
const planRepresentationOptions: Array<{ value: PlanRepresentation; label: string }> = [
  { value: "map", label: "Map" },
  { value: "profile", label: "Profile" },
  { value: "text", label: "Raw" },
];
type IconName =
  | "arrow-left"
  | "arrow-right"
  | "chevron-down"
  | "close"
  | "columns"
  | "compare"
  | "database"
  | "explorer"
  | "file"
  | "filter"
  | "layout"
  | "link"
  | "more"
  | "open"
  | "panel"
  | "pin"
  | "plan"
  | "play"
  | "query"
  | "runs"
  | "schema"
  | "search"
  | "settings"
  | "split"
  | "table";

interface SourceDefinition {
  id: SourceId;
  name: string;
  shortName: string;
  format: string;
  location: string;
  revision: string;
  badge: string;
  proposed: boolean;
  modules: Array<{ icon: IconName; label: string }>;
}

interface IcebergManifest {
  id: string;
  content: string;
  files: number;
  added: number;
  existing: number;
  deleted: number;
  rows: string;
  partitions: string;
  state: string;
}

interface PostgresRelation {
  id: string;
  schema: string;
  name: string;
  kind: string;
  rows: string;
  tableSize: string;
  indexSize: string;
  totalSize: string;
  tablespace: string;
}

interface PlanVisualNode {
  id: string;
  title: string;
  subtitle: string;
  lane: PlanLaneId;
  kind: PlanNodeKind;
  output: string;
  primaryMetric: string;
  secondaryMetric: string;
  sourceLine: number;
  heat: number;
}

interface PrototypeWorkspaceState {
  activeSourceId: SourceId;
  activeSelection: string;
  secondarySourceId: SourceId | null;
  secondarySelection: string;
  comparisonLeftSourceId: SourceId;
  comparisonRightSourceId: SourceId;
  comparisonLeftSelection: string;
  comparisonRightSelection: string;
  comparisonSplitPercent: number;
  observatorySourceId: SourceId;
  observatorySelection: string;
  observatoryField: string;
  pinnedSourceId: SourceId;
  pinnedSelection: string;
  planStage: PlanStage;
  planRepresentation: PlanRepresentation;
  lastTransition: string;
}

type PrototypeWorkspaceUpdate = Dispatch<SetStateAction<PrototypeWorkspaceState>>;

const variants: Array<{ key: VariantKey; name: string; stance: string }> = [
  { key: "A", name: "Docked Inspector", stance: "Default IDE workbench" },
  { key: "B", name: "Comparison Studio", stance: "Compare-first workflow" },
  { key: "C", name: "Evidence Observatory", stance: "Pinned evidence matrix" },
];

const sources: SourceDefinition[] = [
  {
    id: "parquet",
    name: mockOverview.sourceName,
    shortName: "yellow_tripdata",
    format: "Parquet",
    location: mockOverview.sourcePath,
    revision: mockOverview.sourceRevision,
    badge: "P",
    proposed: false,
    modules: [
      { icon: "explorer", label: "Overview" },
      { icon: "schema", label: "Logical Schema" },
      { icon: "table", label: "Row Groups" },
      { icon: "columns", label: "Column Chunks" },
      { icon: "filter", label: "Pages & Indexes" },
      { icon: "runs", label: "Related Runs" },
    ],
  },
  {
    id: "iceberg",
    name: "orders@s8472",
    shortName: "orders@s8472",
    format: "Iceberg",
    location: "s3://warehouse/orders/metadata/v8472.metadata.json",
    revision: "main · snapshot 8472",
    badge: "I",
    proposed: true,
    modules: [
      { icon: "explorer", label: "Overview" },
      { icon: "runs", label: "Refs & Snapshots" },
      { icon: "schema", label: "Schema Evolution" },
      { icon: "table", label: "Manifests" },
      { icon: "file", label: "Data & Delete Files" },
      { icon: "columns", label: "Leaf File Structure" },
      { icon: "runs", label: "Related Runs" },
    ],
  },
  {
    id: "postgres",
    name: "warehouse.orders",
    shortName: "warehouse.orders",
    format: "PostgreSQL",
    location: "analytics / warehouse / public / orders",
    revision: "OID 16421 · observed 16:42:08",
    badge: "PG",
    proposed: true,
    modules: [
      { icon: "explorer", label: "Overview" },
      { icon: "database", label: "Catalog" },
      { icon: "schema", label: "Relation Schema" },
      { icon: "filter", label: "Indexes & Partitions" },
      { icon: "table", label: "Storage" },
      { icon: "runs", label: "Related Runs & Plans" },
    ],
  },
];

const sourceById = Object.fromEntries(sources.map((source) => [source.id, source])) as Record<SourceId, SourceDefinition>;

const initialWorkspaceState: PrototypeWorkspaceState = {
  activeSourceId: "parquet",
  activeSelection: "rg:0",
  secondarySourceId: null,
  secondarySelection: "manifest-00023.avro",
  comparisonLeftSourceId: "parquet",
  comparisonRightSourceId: "iceberg",
  comparisonLeftSelection: "rg:0",
  comparisonRightSelection: "manifest-00023.avro",
  comparisonSplitPercent: 50,
  observatorySourceId: "parquet",
  observatorySelection: "rg:0",
  observatoryField: "pickup_at",
  pinnedSourceId: "postgres",
  pinnedSelection: "public.orders",
  planStage: "physical.executed",
  planRepresentation: "map",
  lastTransition: "Prototype opened with Parquet focus; no production Workspace state was created.",
};

const icebergManifests: IcebergManifest[] = [
  { id: "manifest-00023.avro", content: "data", files: 318, added: 12, existing: 306, deleted: 0, rows: "24.8M", partitions: "dt: 2025-01-01…08", state: "Selected" },
  { id: "manifest-00022.avro", content: "data", files: 284, added: 0, existing: 284, deleted: 0, rows: "21.6M", partitions: "dt: 2025-01-09…14", state: "Referenced" },
  { id: "manifest-00021.avro", content: "deletes", files: 14, added: 3, existing: 11, deleted: 0, rows: "184K", partitions: "dt: 2025-01-01…14", state: "Selected" },
  { id: "manifest-00020.avro", content: "data", files: 301, added: 0, existing: 301, deleted: 0, rows: "23.1M", partitions: "region: 5 values", state: "Pruned" },
  { id: "manifest-00019.avro", content: "data", files: 266, added: 0, existing: 266, deleted: 0, rows: "19.7M", partitions: "unpartitioned", state: "Referenced" },
  { id: "manifest-00018.avro", content: "data", files: 292, added: 0, existing: 292, deleted: 0, rows: "22.9M", partitions: "dt: 2025-01-15…21", state: "Referenced" },
];

const postgresRelations: PostgresRelation[] = [
  { id: "public.orders", schema: "public", name: "orders", kind: "partitioned table", rows: "42.8M est.", tableSize: "7.84 GiB", indexSize: "1.07 GiB", totalSize: "8.91 GiB", tablespace: "pg_default" },
  { id: "public.order_items", schema: "public", name: "order_items", kind: "heap table", rows: "187.2M est.", tableSize: "26.7 GiB", indexSize: "4.7 GiB", totalSize: "31.4 GiB", tablespace: "warehouse_hot" },
  { id: "public.customers", schema: "public", name: "customers", kind: "heap table", rows: "9.4M est.", tableSize: "2.91 GiB", indexSize: "829 MiB", totalSize: "3.72 GiB", tablespace: "pg_default" },
  { id: "audit.order_events", schema: "audit", name: "order_events", kind: "partitioned table", rows: "612M est.", tableSize: "82.1 GiB", indexSize: "12.7 GiB", totalSize: "94.8 GiB", tablespace: "warehouse_cold" },
];

const planLanes: Array<{ id: PlanLaneId; label: string; description: string }> = [
  { id: "read", label: "Read & prune", description: "Source evidence" },
  { id: "exchange", label: "Parallel reduce", description: "Partition boundary" },
  { id: "finish", label: "Finalize", description: "Result shaping" },
];

const planVisualNodes: Record<PlanStage, PlanVisualNode[]> = {
  "logical.unoptimized": [
    { id: "scan", title: "Table Scan", subtitle: "data · 4 projected fields", lane: "read", kind: "scan", output: "128.4M rows", primaryMetric: "Parquet source", secondaryMetric: "line 05", sourceLine: 5, heat: 100 },
    { id: "filter", title: "Filter", subtitle: "pickup_at · January 2025", lane: "read", kind: "filter", output: "128.4M rows", primaryMetric: "Predicate", secondaryMetric: "line 04", sourceLine: 4, heat: 72 },
    { id: "aggregate", title: "Aggregate", subtitle: "borough + pickup_day", lane: "exchange", kind: "aggregate", output: "1,200 groups", primaryMetric: "3 measures", secondaryMetric: "line 03", sourceLine: 3, heat: 58 },
    { id: "project", title: "Projection", subtitle: "5 output fields", lane: "finish", kind: "project", output: "1,200 rows", primaryMetric: "Aliases", secondaryMetric: "line 02", sourceLine: 2, heat: 23 },
    { id: "sort", title: "Sort", subtitle: "trips DESC", lane: "finish", kind: "sort", output: "1,200 rows", primaryMetric: "Nulls first", secondaryMetric: "line 01", sourceLine: 1, heat: 17 },
  ],
  "logical.optimized": [
    { id: "scan", title: "Table Scan", subtitle: "data · projection pushed down", lane: "read", kind: "scan", output: "128.4M rows", primaryMetric: "4 projected fields", secondaryMetric: "line 05", sourceLine: 5, heat: 100 },
    { id: "filter", title: "Filter", subtitle: "pickup_at · simplified range", lane: "read", kind: "filter", output: "128.4M rows", primaryMetric: "Predicate", secondaryMetric: "line 04", sourceLine: 4, heat: 72 },
    { id: "aggregate", title: "Aggregate", subtitle: "borough + pickup_day", lane: "exchange", kind: "aggregate", output: "1,200 groups", primaryMetric: "3 measures", secondaryMetric: "line 03", sourceLine: 3, heat: 58 },
    { id: "project", title: "Projection", subtitle: "aliases retained", lane: "finish", kind: "project", output: "1,200 rows", primaryMetric: "5 output fields", secondaryMetric: "line 02", sourceLine: 2, heat: 23 },
    { id: "sort", title: "Sort", subtitle: "trips DESC", lane: "finish", kind: "sort", output: "1,200 rows", primaryMetric: "Required ordering", secondaryMetric: "line 01", sourceLine: 1, heat: 17 },
  ],
  "physical.planned": [
    { id: "scan", title: "DataSourceExec", subtitle: "Parquet · 8 file groups", lane: "read", kind: "scan", output: "128.4M rows", primaryMetric: "4 columns", secondaryMetric: "line 09", sourceLine: 9, heat: 100 },
    { id: "filter", title: "FilterExec", subtitle: "pickup_at range", lane: "read", kind: "filter", output: "128.4M rows", primaryMetric: "Timestamp μs", secondaryMetric: "line 08", sourceLine: 8, heat: 46 },
    { id: "partial-aggregate", title: "AggregateExec", subtitle: "Partial · 8 partitions", lane: "exchange", kind: "aggregate", output: "38,104 rows", primaryMetric: "Hash groups", secondaryMetric: "line 07", sourceLine: 7, heat: 64 },
    { id: "repartition", title: "RepartitionExec", subtitle: "Hash · borough + day", lane: "exchange", kind: "exchange", output: "38,104 rows", primaryMetric: "8 partitions", secondaryMetric: "line 06", sourceLine: 6, heat: 43 },
    { id: "coalesce", title: "CoalesceBatchesExec", subtitle: "Target 8,192 rows", lane: "exchange", kind: "merge", output: "38,104 rows", primaryMetric: "Batch merge", secondaryMetric: "line 05", sourceLine: 5, heat: 20 },
    { id: "final-aggregate", title: "AggregateExec", subtitle: "FinalPartitioned", lane: "finish", kind: "aggregate", output: "1,200 rows", primaryMetric: "2 group keys", secondaryMetric: "line 04", sourceLine: 4, heat: 49 },
    { id: "project", title: "ProjectionExec", subtitle: "5 expressions", lane: "finish", kind: "project", output: "1,200 rows", primaryMetric: "Schema shape", secondaryMetric: "line 03", sourceLine: 3, heat: 14 },
    { id: "sort", title: "SortExec", subtitle: "trips DESC", lane: "finish", kind: "sort", output: "1,200 rows", primaryMetric: "No spill", secondaryMetric: "line 02", sourceLine: 2, heat: 25 },
    { id: "merge", title: "SortPreservingMerge", subtitle: "Single ordered stream", lane: "finish", kind: "merge", output: "1,200 rows", primaryMetric: "Final merge", secondaryMetric: "line 01", sourceLine: 1, heat: 12 },
  ],
  "physical.executed": [
    { id: "scan", title: "DataSourceExec", subtitle: "9.14 GiB scanned", lane: "read", kind: "scan", output: "128.4M rows", primaryMetric: "1.37 s", secondaryMetric: "0 / 320 pruned", sourceLine: 9, heat: 100 },
    { id: "filter", title: "FilterExec", subtitle: "100% rows passed", lane: "read", kind: "filter", output: "128.4M rows", primaryMetric: "76.3 ms", secondaryMetric: "0% selective", sourceLine: 8, heat: 30 },
    { id: "partial-aggregate", title: "AggregateExec", subtitle: "Partial", lane: "exchange", kind: "aggregate", output: "38,104 rows", primaryMetric: "228.1 ms", secondaryMetric: "42.8 MiB peak", sourceLine: 7, heat: 57 },
    { id: "repartition", title: "RepartitionExec", subtitle: "Hash exchange", lane: "exchange", kind: "exchange", output: "38,104 rows", primaryMetric: "18.7 ms", secondaryMetric: "send time", sourceLine: 6, heat: 24 },
    { id: "coalesce", title: "CoalesceBatches", subtitle: "Batch boundary", lane: "exchange", kind: "merge", output: "38,104 rows", primaryMetric: "5.2 ms", secondaryMetric: "8K target", sourceLine: 5, heat: 12 },
    { id: "final-aggregate", title: "AggregateExec", subtitle: "Final", lane: "finish", kind: "aggregate", output: "1,200 rows", primaryMetric: "89.2 ms", secondaryMetric: "6.4 MiB peak", sourceLine: 4, heat: 34 },
    { id: "project", title: "ProjectionExec", subtitle: "Schema shape", lane: "finish", kind: "project", output: "1,200 rows", primaryMetric: "0.6 ms", secondaryMetric: "5 fields", sourceLine: 3, heat: 5 },
    { id: "sort", title: "SortExec", subtitle: "No spill", lane: "finish", kind: "sort", output: "1,200 rows", primaryMetric: "12.4 ms", secondaryMetric: "0 spills", sourceLine: 2, heat: 19 },
    { id: "merge", title: "SortPreservingMerge", subtitle: "Ordered output", lane: "finish", kind: "merge", output: "1,200 rows", primaryMetric: "3.8 ms", secondaryMetric: "terminal", sourceLine: 1, heat: 9 },
  ],
};

const parquetRows = mockRowGroups.slice(0, 10);
const integerFormatter = new Intl.NumberFormat("en-US");
const isDevelopment = Boolean(
  (import.meta as ImportMeta & { env?: { DEV?: boolean } }).env?.DEV,
);

export function MatureWorkbenchPrototype() {
  const [variant, setVariant] = useState<VariantKey>(readVariant);
  const [appearance, setAppearance] = useState<Appearance>("dark");
  const [density, setDensity] = useState<Density>("compact");
  const [workspace, setWorkspace] = useState<PrototypeWorkspaceState>(initialWorkspaceState);

  const moveVariant = useCallback((offset: number) => {
    const currentIndex = variants.findIndex((item) => item.key === variant);
    const next = variants[(currentIndex + offset + variants.length) % variants.length].key;
    setVariant(next);
    setVariantInUrl(next);
    setWorkspace((current) => ({
      ...current,
      lastTransition: `Prototype switcher opened ${next}; the in-memory Document and Plan context was retained.`,
    }));
  }, [variant]);

  const transitionTo = useCallback((next: VariantKey, reason: string) => {
    setVariant(next);
    setVariantInUrl(next);
    setWorkspace((current) => ({ ...current, lastTransition: reason }));
  }, []);

  const enterComparison = useCallback(() => {
    setWorkspace((current) => {
      if (!current.secondarySourceId) return current;
      return {
        ...current,
        comparisonLeftSourceId: current.activeSourceId,
        comparisonRightSourceId: current.secondarySourceId,
        comparisonLeftSelection: current.activeSelection,
        comparisonRightSelection: current.secondarySelection,
      };
    });
    transitionTo("B", "Two independent Panes were enrolled as Comparison participants; no semantic alignment was inferred.");
  }, [transitionTo]);

  const openObservatory = useCallback((focusSide: "LEFT" | "RIGHT") => {
    setWorkspace((current) => {
      const focusLeft = focusSide === "LEFT";
      return {
        ...current,
        observatorySourceId: focusLeft ? current.comparisonLeftSourceId : current.comparisonRightSourceId,
        observatorySelection: focusLeft ? current.comparisonLeftSelection : current.comparisonRightSelection,
        pinnedSourceId: focusLeft ? current.comparisonRightSourceId : current.comparisonLeftSourceId,
        pinnedSelection: focusLeft ? current.comparisonRightSelection : current.comparisonLeftSelection,
      };
    });
    transitionTo("C", `Participant ${focusSide === "LEFT" ? "A" : "B"} became the Observatory focus; the other participant was pinned by revision.`);
  }, [transitionTo]);

  const returnToWorkspace = useCallback(() => {
    setWorkspace((current) => {
      const latestSelection = (sourceId: SourceId, fallback: string) => {
        if (current.comparisonLeftSourceId === sourceId) return current.comparisonLeftSelection;
        if (current.comparisonRightSourceId === sourceId) return current.comparisonRightSelection;
        return fallback;
      };
      return {
        ...current,
        activeSelection: latestSelection(current.activeSourceId, current.activeSelection),
        secondarySelection: current.secondarySourceId
          ? latestSelection(current.secondarySourceId, current.secondarySelection)
          : current.secondarySelection,
      };
    });
    transitionTo("A", "Returned to the original Workspace Pane arrangement; only matching Document selections were refreshed.");
  }, [transitionTo]);

  useEffect(() => {
    const handleKey = (event: KeyboardEvent) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      const target = event.target as HTMLElement | null;
      if (target?.closest("input, textarea, select, button, [tabindex], [contenteditable='true'], [role='tab'], [role='treeitem'], [role='separator']")) return;
      event.preventDefault();
      moveVariant(event.key === "ArrowLeft" ? -1 : 1);
    };
    window.addEventListener("keydown", handleKey);
    return () => window.removeEventListener("keydown", handleKey);
  }, [moveVariant]);

  useEffect(() => {
    const handlePopState = () => setVariant(readVariant());
    window.addEventListener("popstate", handlePopState);
    return () => window.removeEventListener("popstate", handlePopState);
  }, []);

  const activeVariant = variants.find((item) => item.key === variant) ?? variants[0];

  return (
    <main className="mwp-root" data-appearance={appearance} data-density={density}>
      <PrototypeLabBar
        appearance={appearance}
        density={density}
        variant={activeVariant}
        workspace={workspace}
        onAppearance={setAppearance}
        onDensity={setDensity}
      />

      <section className="mwp-stage" aria-label={`${activeVariant.name} prototype`}>
        {variant === "A" && <DockedInspectorVariant workspace={workspace} onWorkspace={setWorkspace} onEnterComparison={enterComparison} />}
        {variant === "B" && <ComparisonStudioVariant workspace={workspace} onWorkspace={setWorkspace} onOpenObservatory={openObservatory} onReturnWorkspace={returnToWorkspace} />}
        {variant === "C" && <EvidenceObservatoryVariant workspace={workspace} onWorkspace={setWorkspace} onReturnComparison={() => transitionTo("B", "Returned to the same Comparison participants and Pane state.")} onReturnWorkspace={returnToWorkspace} />}
      </section>

      {isDevelopment && (
        <VariantSwitcher
          variant={activeVariant}
          onPrevious={() => moveVariant(-1)}
          onNext={() => moveVariant(1)}
        />
      )}
    </main>
  );
}

function PrototypeLabBar({
  appearance,
  density,
  variant,
  workspace,
  onAppearance,
  onDensity,
}: {
  appearance: Appearance;
  density: Density;
  variant: (typeof variants)[number];
  workspace: PrototypeWorkspaceState;
  onAppearance(value: Appearance): void;
  onDensity(value: Density): void;
}) {
  return (
    <aside className="mwp-lab" aria-label="Prototype controls">
      <div className="mwp-lab__identity">
        <span className="mwp-prototype-badge">PROPOSED · STATIC MOCK</span>
        <div>
          <strong>Mature Workbench Journey</strong>
          <small>Browser-only context-flow study · no Tauri bridge</small>
        </div>
      </div>

      <div className="mwp-lab__controls">
        <SegmentedControl
          label="Appearance"
          value={appearance}
          options={["light", "dark"]}
          onChange={(value) => onAppearance(value as Appearance)}
        />
        <SegmentedControl
          label="Density"
          value={density}
          options={["comfortable", "compact"]}
          onChange={(value) => onDensity(value as Density)}
        />
      </div>

      <output className="mwp-lab__state" role="status" aria-live="polite">
        <strong>{variant.key} · {variant.name}</strong>
        <span>{workspaceContextLabel(variant.key, workspace)} · {planStageLabel(workspace.planStage)} / {capitalize(workspace.planRepresentation)}</span>
        <small>{workspace.lastTransition}</small>
      </output>
    </aside>
  );
}

function SegmentedControl({ label, value, options, onChange }: { label: string; value: string; options: string[]; onChange(value: string): void }) {
  return (
    <div className="mwp-lab-segment" role="group" aria-label={label}>
      <span>{label}</span>
      <div>
        {options.map((option) => (
          <button
            key={option}
            className={option === value ? "is-active" : ""}
            type="button"
            aria-pressed={option === value}
            onClick={() => onChange(option)}
          >
            {capitalize(option)}
          </button>
        ))}
      </div>
    </div>
  );
}

function VariantSwitcher({ variant, onPrevious, onNext }: { variant: (typeof variants)[number]; onPrevious(): void; onNext(): void }) {
  return (
    <nav className="mwp-switcher" aria-label="Design variants">
      <button type="button" aria-label="Previous variant" onClick={onPrevious}><Icon name="arrow-left" /></button>
      <span><strong>{variant.key}</strong><i />{variant.name}</span>
      <button type="button" aria-label="Next variant" onClick={onNext}><Icon name="arrow-right" /></button>
    </nav>
  );
}

// MARK: - A — Docked Inspector

function DockedInspectorVariant({
  workspace,
  onWorkspace,
  onEnterComparison,
}: {
  workspace: PrototypeWorkspaceState;
  onWorkspace: PrototypeWorkspaceUpdate;
  onEnterComparison(): void;
}) {
  const [toolTab, setToolTab] = useState<ToolTab>("plan");
  const [inspectorOpen, setInspectorOpen] = useState(true);
  const sourceId = workspace.activeSourceId;
  const selectedKey = workspace.activeSelection;
  const secondarySourceId = workspace.secondarySourceId;
  const secondarySelection = workspace.secondarySelection;
  const source = sourceById[sourceId];

  const selectSource = (id: SourceId) => {
    onWorkspace((current) => ({
      ...current,
      activeSourceId: id,
      activeSelection: current.activeSourceId === id ? current.activeSelection : defaultSelection(id),
    }));
  };

  const toggleSplit = () => {
    onWorkspace((current) => {
      if (current.secondarySourceId) return { ...current, secondarySourceId: null };
      const nextSourceId: SourceId = current.activeSourceId === "iceberg" ? "postgres" : "iceberg";
      return {
        ...current,
        secondarySourceId: nextSourceId,
        secondarySelection: defaultSelection(nextSourceId),
      };
    });
  };

  return (
    <article className={`mwp-app mwp-variant-a ${inspectorOpen ? "has-inspector" : ""}`}>
      <ApplicationBar
        title="Prisena"
        context="Inspection Workspace"
        center={<CommandSearch />}
        actions={(
          <>
            <ToolbarButton icon="open" label="Open source" />
            <ToolbarButton icon="layout" label="Layout" />
            <ToolbarButton icon="panel" label="Inspector" active={inspectorOpen} onClick={() => setInspectorOpen((current) => !current)} />
          </>
        )}
      />

      <div className="a-shell">
        <ActivityRail />
        <SourceExplorer sourceId={sourceId} onSelectSource={selectSource} />

        <section className="a-editor-stack">
          <DocumentTabs
            sourceId={sourceId}
            split={secondarySourceId !== null}
            onSelect={selectSource}
            onSplit={toggleSplit}
            onCompare={onEnterComparison}
          />
          <div className={`a-editor-groups ${secondarySourceId ? "is-split" : ""}`}>
            <div className="a-editor-pane">
              <PaneHeader
                source={source}
                title={defaultViewTitle(sourceId)}
                subtitle={sourceId === "parquet" ? "Footer evidence · page 1 of 40" : sourceId === "iceberg" ? "Snapshot-bound metadata" : "Catalog observation · estimates labeled"}
                trailing={<PaneActions />}
              />
              <FormatTable sourceId={sourceId} selectedKey={selectedKey} onSelect={(key) => onWorkspace((current) => ({ ...current, activeSelection: key }))} />
            </div>
            {secondarySourceId && (
              <div className="a-editor-pane">
                <PaneHeader
                  source={sourceById[secondarySourceId]}
                  title={defaultViewTitle(secondarySourceId)}
                  subtitle="Independent Pane Navigation State · STATIC MOCK"
                  trailing={<PaneActions />}
                />
                <FormatTable sourceId={secondarySourceId} selectedKey={secondarySelection} onSelect={(key) => onWorkspace((current) => ({ ...current, secondarySelection: key }))} />
              </div>
            )}
          </div>

          <ToolWindow
            tab={toolTab}
            onTab={setToolTab}
            planStage={workspace.planStage}
            onPlanStage={(planStage) => onWorkspace((current) => ({ ...current, planStage }))}
            planRepresentation={workspace.planRepresentation}
            onPlanRepresentation={(planRepresentation) => onWorkspace((current) => ({ ...current, planRepresentation }))}
          />
        </section>

        {inspectorOpen && <EvidenceInspector sourceId={sourceId} selectedKey={selectedKey} />}
      </div>

      <StatusBar items={[
        "Layout: Tabs-first",
        secondarySourceId ? `Split: ${source.format} | ${sourceById[secondarySourceId].format}` : `${source.format} document`,
        secondarySourceId ? "Split: independent · Compare available" : "Single pane",
        "Read only",
        "Static mock Documents",
      ]} />
    </article>
  );
}

function ActivityRail() {
  return (
    <nav className="activity-rail" aria-label="Workbench areas">
      <button className="is-active" type="button" aria-label="Sources"><Icon name="explorer" /><span>Sources</span></button>
      <button type="button" aria-label="Search"><Icon name="search" /><span>Search</span></button>
      <button type="button" aria-label="Runs"><Icon name="runs" /><span>Runs</span><i>1</i></button>
      <button type="button" aria-label="Compare"><Icon name="compare" /><span>Compare</span></button>
      <div />
      <button type="button" aria-label="Settings"><Icon name="settings" /><span>Settings</span></button>
    </nav>
  );
}

function SourceExplorer({ sourceId, onSelectSource }: { sourceId: SourceId; onSelectSource(id: SourceId): void }) {
  const source = sourceById[sourceId];
  return (
    <aside className="source-explorer">
      <PanelTitle title="Sources" actions={<ToolbarButton icon="more" label="Source actions" compact />} />
      <div className="source-tree">
        <TreeGroup label="OPEN TARGETS" expanded>
          {sources.map((item) => (
            <button key={item.id} className={`source-tree__source ${item.id === sourceId ? "is-selected" : ""}`} type="button" onClick={() => onSelectSource(item.id)}>
              <FormatBadge source={item} />
              <span><strong>{item.shortName}</strong><small>{item.format}{item.proposed ? " · MOCK" : ""}</small></span>
              <Icon name="close" />
            </button>
          ))}
        </TreeGroup>

        <TreeGroup label={source.format.toUpperCase()} expanded>
          {source.modules.map((module, index) => (
            <button key={module.label} className={index === (sourceId === "iceberg" ? 3 : sourceId === "postgres" ? 1 : 2) ? "is-current" : ""} type="button">
              <Icon name={module.icon} /><span>{module.label}</span>
            </button>
          ))}
        </TreeGroup>
      </div>
      <button className="source-explorer__add" type="button"><Icon name="open" /> Add source</button>
    </aside>
  );
}

function DocumentTabs({
  sourceId,
  split = false,
  onSelect,
  onSplit,
  onCompare,
}: {
  sourceId: SourceId;
  split?: boolean;
  onSelect(id: SourceId): void;
  onSplit?(): void;
  onCompare?(): void;
}) {
  return (
    <div className="document-tabs" role="tablist" aria-label="Open sources">
      {sources.map((source) => (
        <button key={source.id} className={source.id === sourceId ? "is-active" : ""} type="button" role="tab" aria-selected={source.id === sourceId} onClick={() => onSelect(source.id)}>
          <FormatBadge source={source} small />
          <span>{source.name}</span>
          {source.proposed && <em>MOCK</em>}
          <Icon name="close" />
        </button>
      ))}
      <button className="document-tabs__add" type="button" aria-label="Open another source"><Icon name="open" /></button>
      <span />
      {split && onCompare && (
        <button className="document-tabs__layout document-tabs__compare" type="button" onClick={onCompare}>
          <Icon name="compare" /> Compare in Studio
        </button>
      )}
      {onSplit && (
        <button className={`document-tabs__layout ${split ? "is-active" : ""}`} type="button" aria-pressed={split} onClick={onSplit}>
          <Icon name="split" /> Split
        </button>
      )}
    </div>
  );
}

function ToolWindow({
  tab,
  onTab,
  planStage,
  onPlanStage,
  planRepresentation,
  onPlanRepresentation,
}: {
  tab: ToolTab;
  onTab(value: ToolTab): void;
  planStage: PlanStage;
  onPlanStage(value: PlanStage): void;
  planRepresentation: PlanRepresentation;
  onPlanRepresentation(value: PlanRepresentation): void;
}) {
  return (
    <section className="tool-window">
      <div className="tool-window__tabs" role="tablist" aria-label="Evidence tools">
        {(["query", "plan", "results", "batches"] as ToolTab[]).map((item) => (
          <button key={item} className={item === tab ? "is-active" : ""} type="button" role="tab" aria-selected={item === tab} onClick={() => onTab(item)}>
            {capitalize(item)}{item === "results" ? " 1,200" : item === "batches" ? " 12" : ""}
          </button>
        ))}
        <span />
        <strong>{mockQueryResult.runId}</strong>
        <em>Completed · 1.842 s</em>
        <ToolbarButton icon="panel" label="Maximize panel" compact />
        <ToolbarButton icon="close" label="Close panel" compact />
      </div>
      <div className="tool-window__content">
        {tab === "plan" && <PlanEvidence stage={planStage} onStage={onPlanStage} representation={planRepresentation} onRepresentation={onPlanRepresentation} />}
        {tab === "query" && <QueryEvidence />}
        {tab === "results" && <QueryResults />}
        {tab === "batches" && <BatchEvidence />}
      </div>
    </section>
  );
}

// MARK: - B — Comparison Studio

function ComparisonStudioVariant({
  workspace,
  onWorkspace,
  onOpenObservatory,
  onReturnWorkspace,
}: {
  workspace: PrototypeWorkspaceState;
  onWorkspace: PrototypeWorkspaceUpdate;
  onOpenObservatory(side: "LEFT" | "RIGHT"): void;
  onReturnWorkspace(): void;
}) {
  const [draggedSourceId, setDraggedSourceId] = useState<SourceId | null>(null);
  const [dropSide, setDropSide] = useState<"LEFT" | "RIGHT" | null>(null);
  const leftSourceId = workspace.comparisonLeftSourceId;
  const rightSourceId = workspace.comparisonRightSourceId;
  const leftSelection = workspace.comparisonLeftSelection;
  const rightSelection = workspace.comparisonRightSelection;
  const splitPercent = workspace.comparisonSplitPercent;
  const planStage = workspace.planStage;
  const planRepresentation = workspace.planRepresentation;
  const leftSource = sourceById[leftSourceId];
  const rightSource = sourceById[rightSourceId];

  const setSplitPercent = (next: number | ((current: number) => number)) => {
    onWorkspace((current) => ({
      ...current,
      comparisonSplitPercent: typeof next === "function" ? next(current.comparisonSplitPercent) : next,
    }));
  };

  const assignSource = (side: "LEFT" | "RIGHT", sourceId: SourceId) => {
    onWorkspace((current) => side === "LEFT"
      ? { ...current, comparisonLeftSourceId: sourceId, comparisonLeftSelection: defaultSelection(sourceId) }
      : { ...current, comparisonRightSourceId: sourceId, comparisonRightSelection: defaultSelection(sourceId) });
    setDraggedSourceId(null);
    setDropSide(null);
  };

  const swapSides = () => {
    onWorkspace((current) => ({
      ...current,
      comparisonLeftSourceId: current.comparisonRightSourceId,
      comparisonRightSourceId: current.comparisonLeftSourceId,
      comparisonLeftSelection: current.comparisonRightSelection,
      comparisonRightSelection: current.comparisonLeftSelection,
    }));
  };

  const resetLayout = () => {
    onWorkspace((current) => ({
      ...current,
      comparisonLeftSourceId: "parquet",
      comparisonRightSourceId: "iceberg",
      comparisonLeftSelection: "rg:0",
      comparisonRightSelection: "manifest-00023.avro",
      comparisonSplitPercent: 50,
    }));
    setDraggedSourceId(null);
    setDropSide(null);
  };

  return (
    <article className="mwp-app mwp-variant-b">
      <ApplicationBar
        title="Prisena Compare"
        context="Physical organization"
        center={(
          <div className="compare-command">
            <span>{leftSource.name}</span><Icon name="compare" /><span>{rightSource.name}</span>
          </div>
        )}
        actions={(
          <>
            <ToolbarButton icon="arrow-left" label="Back to workspace" onClick={onReturnWorkspace} />
            <ToolbarButton icon="compare" label="Swap sides" onClick={swapSides} />
            <button className="link-toggle" type="button" aria-label="Linked selection unavailable" title="No Comparison Capability or Alignment is available in this static mock" disabled><Icon name="link" /><span>Link unavailable</span></button>
            <ToolbarButton icon="layout" label="Reset comparison layout" onClick={resetLayout} />
          </>
        )}
      />

      <ComparisonFacts
        leftSourceId={leftSourceId}
        rightSourceId={rightSourceId}
        draggedSourceId={draggedSourceId}
        onDragStart={setDraggedSourceId}
        onDragEnd={() => {
          setDraggedSourceId(null);
          setDropSide(null);
        }}
        onAssign={(side) => {
          if (draggedSourceId) assignSource(side, draggedSourceId);
        }}
        onCancel={() => setDraggedSourceId(null)}
      />

      <div
        className={`compare-workspace ${draggedSourceId ? "is-dragging" : ""}`}
        style={{ "--compare-left": `${splitPercent}%` } as CSSProperties}
      >
        <ComparePane
          side="LEFT"
          source={leftSource}
          viewTitle={defaultViewTitle(leftSourceId)}
          selectedKey={leftSelection}
          dropActive={dropSide === "LEFT"}
          onSelect={(comparisonLeftSelection) => onWorkspace((current) => ({ ...current, comparisonLeftSelection }))}
          onObserve={() => onOpenObservatory("LEFT")}
          onDragStart={setDraggedSourceId}
          onDragEnd={() => setDraggedSourceId(null)}
          onDropSource={(sourceId) => assignSource("LEFT", sourceId)}
          onDropState={(active) => setDropSide(active ? "LEFT" : null)}
        />

        <div
          className="comparison-rail"
          role="separator"
          tabIndex={0}
          aria-label="Resize comparison participants"
          aria-orientation="vertical"
          aria-valuemin={28}
          aria-valuemax={72}
          aria-valuenow={Math.round(splitPercent)}
          aria-valuetext={`Participant A ${Math.round(splitPercent)} percent; participant B ${100 - Math.round(splitPercent)} percent`}
          onPointerDown={(event) => beginComparisonResize(event, setSplitPercent)}
          onKeyDown={(event) => {
            if (event.key === "ArrowLeft") setSplitPercent((value) => Math.max(28, value - 2));
            else if (event.key === "ArrowRight") setSplitPercent((value) => Math.min(72, value + 2));
            else if (event.key === "Home") setSplitPercent(50);
            else return;
            event.preventDefault();
          }}
        >
          <span>Independent</span>
          <i />
          <button type="button" tabIndex={-1} aria-hidden="true" title="Drag divider">⋮</button>
          <i />
          <span>No alignment</span>
        </div>

        <ComparePane
          side="RIGHT"
          source={rightSource}
          viewTitle={defaultViewTitle(rightSourceId)}
          selectedKey={rightSelection}
          dropActive={dropSide === "RIGHT"}
          onSelect={(comparisonRightSelection) => onWorkspace((current) => ({ ...current, comparisonRightSelection }))}
          onObserve={() => onOpenObservatory("RIGHT")}
          onDragStart={setDraggedSourceId}
          onDragEnd={() => setDraggedSourceId(null)}
          onDropSource={(sourceId) => assignSource("RIGHT", sourceId)}
          onDropState={(active) => setDropSide(active ? "RIGHT" : null)}
        />
      </div>

      <section className="compare-plan-shelf">
        <div className="compare-plan-shelf__header">
          <div><Icon name="plan" /><strong>Plan evidence</strong><span>Run/Target-bound; costs are not normalized</span></div>
          <div className="plan-control-cluster">
            <PlanRepresentationTabs representation={planRepresentation} onRepresentation={(value) => onWorkspace((current) => ({ ...current, planRepresentation: value }))} />
            <PlanStageTabs stage={planStage} onStage={(value) => onWorkspace((current) => ({ ...current, planStage: value }))} />
          </div>
        </div>
        <div className="compare-plan-shelf__body">
          <div className="compare-plan-shelf__left">
            {leftSourceId === "parquet"
              ? <PlanSurface stage={planStage} representation={planRepresentation} compact />
              : <EmptyPlan source={leftSource} />}
          </div>
          <div className="compare-plan-shelf__right">
            {rightSourceId === "parquet"
              ? <PlanSurface stage={planStage} representation={planRepresentation} compact />
              : <EmptyPlan source={rightSource} />}
          </div>
        </div>
      </section>

      <StatusBar items={[
        "Layout: Comparison Studio",
        `A ${leftSource.format} · B ${rightSource.format}`,
        `Split ${Math.round(splitPercent)} / ${100 - Math.round(splitPercent)}`,
        "Independent selections",
        "Alignment capability unavailable",
        "Static mock",
      ]} />
    </article>
  );
}

function ComparisonFacts({
  leftSourceId,
  rightSourceId,
  draggedSourceId,
  onDragStart,
  onDragEnd,
  onAssign,
  onCancel,
}: {
  leftSourceId: SourceId;
  rightSourceId: SourceId;
  draggedSourceId: SourceId | null;
  onDragStart(sourceId: SourceId): void;
  onDragEnd(): void;
  onAssign(side: "LEFT" | "RIGHT"): void;
  onCancel(): void;
}) {
  return (
    <div className="comparison-facts">
      <div className="comparison-source-tray">
        <span><Icon name="open" /> DRAG DOCUMENT</span>
        <div className="comparison-source-tray__documents">
          {sources.map((source) => (
            <button
              key={source.id}
              className={draggedSourceId === source.id ? "is-dragging" : ""}
              type="button"
              draggable
              aria-pressed={draggedSourceId === source.id}
              title={`Drag ${source.name} into participant A or B`}
              onClick={() => onDragStart(source.id)}
              onDragStart={(event) => writeSourceDrag(event, source.id, onDragStart)}
              onDragEnd={onDragEnd}
            >
              <FormatBadge source={source} small />
              <span>{source.shortName}</span>
            </button>
          ))}
        </div>
        {draggedSourceId && (
          <div className="comparison-source-tray__assign" aria-label="Place selected mock Document">
            <button type="button" aria-label="Place selected Document in participant A" onClick={() => onAssign("LEFT")}>A</button>
            <button type="button" aria-label="Place selected Document in participant B" onClick={() => onAssign("RIGHT")}>B</button>
            <button type="button" aria-label="Cancel Document placement" onClick={onCancel}>×</button>
          </div>
        )}
      </div>
      <Fact label="Records" left={recordScope(leftSourceId)} right={recordScope(rightSourceId)} state="Separate scopes" />
      <Fact label="Organization" left={organizationScope(leftSourceId)} right={organizationScope(rightSourceId)} state="Native terms retained" />
      <span className="comparison-link-state"><Icon name="link" />No alignment</span>
    </div>
  );
}

function Fact({ label, left, right, state }: { label: string; left: string; right: string; state: string }) {
  return (
    <div className="comparison-fact">
      <small>{label}</small>
      <strong><b>A</b> {left} <i>·</i> <b>B</b> {right}</strong>
      <em>{state}</em>
    </div>
  );
}

function ComparePane({
  side,
  source,
  viewTitle,
  selectedKey,
  dropActive,
  onSelect,
  onObserve,
  onDragStart,
  onDragEnd,
  onDropSource,
  onDropState,
}: {
  side: "LEFT" | "RIGHT";
  source: SourceDefinition;
  viewTitle: string;
  selectedKey: string;
  dropActive: boolean;
  onSelect(key: string): void;
  onObserve(): void;
  onDragStart(sourceId: SourceId): void;
  onDragEnd(): void;
  onDropSource(sourceId: SourceId): void;
  onDropState(active: boolean): void;
}) {
  return (
    <section
      className={`compare-pane ${dropActive ? "is-drop-target" : ""}`}
      onDragEnter={(event) => {
        event.preventDefault();
        onDropState(true);
      }}
      onDragOver={(event) => {
        event.preventDefault();
        event.dataTransfer.dropEffect = "copy";
      }}
      onDragLeave={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) onDropState(false);
      }}
      onDrop={(event) => {
        event.preventDefault();
        const sourceId = readSourceDrag(event);
        if (sourceId) onDropSource(sourceId);
        else onDropState(false);
      }}
    >
      {dropActive && <div className="compare-drop-preview"><Icon name="split" /><strong>Place in participant {side === "LEFT" ? "A" : "B"}</strong><span>Copy as an independent read-only Pane</span></div>}
      <div className="compare-pane__tabs">
        <span>{side}</span>
        <button
          className="is-active"
          type="button"
          draggable
          title="Drag this Document Tab to the other participant"
          onDragStart={(event) => writeSourceDrag(event, source.id, onDragStart)}
          onDragEnd={onDragEnd}
        ><FormatBadge source={source} small />{source.name}<Icon name="close" /></button>
        <i />
        <ToolbarButton icon="pin" label={`Observe participant ${side === "LEFT" ? "A" : "B"}`} compact onClick={onObserve} />
        <ToolbarButton icon="open" label="Add compare source" compact />
      </div>
      <PaneHeader
        source={source}
        title={viewTitle}
        subtitle={comparePaneSubtitle(source.id)}
        trailing={<span className="compare-pane__scope">{comparePaneScope(source.id)}</span>}
      />
      <FormatTable sourceId={source.id} selectedKey={selectedKey} onSelect={onSelect} compare />
    </section>
  );
}

// MARK: - C — Evidence Observatory

function EvidenceObservatoryVariant({
  workspace,
  onWorkspace,
  onReturnComparison,
  onReturnWorkspace,
}: {
  workspace: PrototypeWorkspaceState;
  onWorkspace: PrototypeWorkspaceUpdate;
  onReturnComparison(): void;
  onReturnWorkspace(): void;
}) {
  const sourceId = workspace.observatorySourceId;
  const selectedKey = workspace.observatorySelection;
  const selectedField = workspace.observatoryField;
  const planBindingVisible = sourceId === "parquet" || workspace.pinnedSourceId === "parquet";
  const source = sourceById[sourceId];
  const pinnedSource = sourceById[workspace.pinnedSourceId];

  const selectSource = (nextSourceId: SourceId) => {
    onWorkspace((current) => ({
      ...current,
      observatorySourceId: nextSourceId,
      observatorySelection: defaultSelection(nextSourceId),
    }));
  };

  return (
    <article className="mwp-app mwp-variant-c">
      <ApplicationBar
        title="Prisena"
        context="Evidence Observatory"
        center={<CommandSearch />}
        actions={(
          <>
            <ToolbarButton icon="compare" label="Back to comparison" onClick={onReturnComparison} />
            <ToolbarButton icon="explorer" label="Return to workspace" onClick={onReturnWorkspace} />
            <ToolbarButton icon="pin" label={`Pinned ${pinnedSource.format} reference`} active />
          </>
        )}
      />

      <DocumentTabs sourceId={sourceId} onSelect={selectSource} />

      <div className="observatory-grid">
        <section className="observatory-primary">
          <PaneHeader
            source={source}
            title={sourceId === "parquet" ? "Logical Schema" : defaultViewTitle(sourceId)}
            subtitle={sourceId === "parquet" ? "Select a field to inspect its physical evidence" : "Format-native evidence projection"}
            trailing={<PaneActions />}
          />
          {sourceId === "parquet"
            ? <SchemaEvidence selected={selectedField} onSelect={(observatoryField) => onWorkspace((current) => ({ ...current, observatoryField }))} />
            : <FormatTable sourceId={sourceId} selectedKey={selectedKey} onSelect={(observatorySelection) => onWorkspace((current) => ({ ...current, observatorySelection }))} />}
        </section>

        <PinnedReference sourceId={workspace.pinnedSourceId} selectedKey={workspace.pinnedSelection} />

        <section className="observatory-plan">
          <div className="matrix-panel-title"><div><Icon name="plan" /><strong>Plan Evidence</strong><span>{planBindingVisible ? `Run Target: Parquet ${mockOverview.sourceRevision} · ${mockQueryResult.runId}` : "No shown Target matches the mock Run binding"}</span></div><div className="plan-control-cluster"><PlanRepresentationTabs representation={workspace.planRepresentation} onRepresentation={(planRepresentation) => onWorkspace((current) => ({ ...current, planRepresentation }))} /><PlanStageTabs stage={workspace.planStage} onStage={(planStage) => onWorkspace((current) => ({ ...current, planStage }))} /></div></div>
          {planBindingVisible
            ? <PlanSurface stage={workspace.planStage} representation={workspace.planRepresentation} compact />
            : <EmptyPlan source={source} />}
        </section>

        {sourceId === "parquet"
          ? <FieldInspector field={selectedField} />
          : <FormatSelectionInspector sourceId={sourceId} selectedKey={selectedKey} />}
      </div>

      <StatusBar items={[
        "Layout: Evidence Observatory",
        `Focus: ${source.format} · ${formatSelectionLabel(sourceId, sourceId === "parquet" ? selectedField : selectedKey)}`,
        `Pinned: ${pinnedSource.format} · ${formatSelectionLabel(workspace.pinnedSourceId, workspace.pinnedSelection)}`,
        planBindingVisible ? "Plan Target Binding: Parquet revision" : "No matching Plan Target Binding",
        "No inferred alignment",
        "Static mock",
      ]} />
    </article>
  );
}

// MARK: - Shared evidence surfaces

function ApplicationBar({ title, context, center, actions }: { title: string; context: string; center: ReactNode; actions: ReactNode }) {
  return (
    <header className="application-bar">
      <div className="application-bar__brand"><span className="brand-mark">P</span><strong>{title}</strong><i /> <span>{context}</span></div>
      <div className="application-bar__center">{center}</div>
      <div className="application-bar__actions">{actions}</div>
    </header>
  );
}

function CommandSearch() {
  return (
    <button className="command-search" type="button"><Icon name="search" /><span>Search sources, fields, runs…</span><kbd>⌘K</kbd></button>
  );
}

function ToolbarButton({ icon, label, compact = false, active = false, onClick }: { icon: IconName; label: string; compact?: boolean; active?: boolean; onClick?(): void }) {
  return (
    <button className={`toolbar-button ${compact ? "is-compact" : ""} ${active ? "is-active" : ""}`} type="button" title={label} aria-label={label} aria-pressed={active || undefined} onClick={onClick}>
      <Icon name={icon} />{!compact && <span>{label}</span>}
    </button>
  );
}

function PaneActions() {
  return <div className="pane-actions"><ToolbarButton icon="filter" label="Filter" compact /><ToolbarButton icon="columns" label="Columns" compact /><ToolbarButton icon="split" label="Open to side" compact /><ToolbarButton icon="more" label="More" compact /></div>;
}

function PaneHeader({ source, title, subtitle, trailing }: { source: SourceDefinition; title: string; subtitle: string; trailing?: ReactNode }) {
  return (
    <header className="pane-header">
      <div><h2>{title}</h2><p>{subtitle}</p></div>
      {source.proposed && <span className="static-mock-label">STATIC MOCK</span>}
      <span />
      {trailing}
    </header>
  );
}

function PanelTitle({ title, actions }: { title: string; actions?: ReactNode }) {
  return <header className="panel-title"><strong>{title}</strong><span />{actions}</header>;
}

function TreeGroup({ label, expanded, children }: { label: string; expanded?: boolean; children: ReactNode }) {
  return (
    <section className="tree-group">
      <button className="tree-group__title" type="button"><Icon name="chevron-down" /><strong>{label}</strong></button>
      {expanded && <div>{children}</div>}
    </section>
  );
}

function FormatBadge({ source, small = false }: { source: SourceDefinition; small?: boolean }) {
  return <span className={`format-badge format-badge--${source.id} ${small ? "is-small" : ""}`}>{source.badge}</span>;
}

function FormatTable({ sourceId, selectedKey, onSelect, compare = false }: { sourceId: SourceId; selectedKey: string; onSelect(key: string): void; compare?: boolean }) {
  if (sourceId === "iceberg") return <IcebergTable selectedKey={selectedKey} onSelect={onSelect} compare={compare} />;
  if (sourceId === "postgres") return <PostgresTable selectedKey={selectedKey} onSelect={onSelect} compare={compare} />;
  return <ParquetTable selectedKey={selectedKey} onSelect={onSelect} compare={compare} />;
}

function ParquetTable({ selectedKey, onSelect, compare = false }: { selectedKey: string; onSelect(key: string): void; compare?: boolean }) {
  return (
    <div className="evidence-table-scroll">
      <table className={`evidence-table parquet-table ${compare ? "is-compare" : ""}`}>
        <thead><tr><th>Row Group</th><th className="numeric">Rows</th><th className="numeric">Column Chunks</th><th className="numeric">Compressed</th><th className="numeric">Uncompressed</th><th className="numeric">Ratio</th><th>Statistics</th><th>Indexes</th></tr></thead>
        <tbody>
          {parquetRows.map((row) => {
            const key = `rg:${row.ordinal}`;
            return (
              <tr key={key} className={selectedKey === key ? "is-selected" : ""} tabIndex={0} aria-selected={selectedKey === key} onClick={() => onSelect(key)}>
                <td><strong>#{row.ordinal}</strong><small>{row.sortKey ?? "Unsorted"}</small></td>
                <td className="numeric">{integerFormatter.format(row.rows)}</td>
                <td className="numeric">{row.columns}</td>
                <td className="numeric">{formatBytes(row.compressedBytes)}</td>
                <td className="numeric">{formatBytes(row.uncompressedBytes)}</td>
                <td className="numeric">{(row.uncompressedBytes / row.compressedBytes).toFixed(2)}×</td>
                <td><Coverage value={row.ordinal === 3 ? 0.92 : 1} /></td>
                <td><EvidenceState tone={row.ordinal === 3 ? "warning" : "positive"}>{row.ordinal === 3 ? "18/20" : "20/20"}</EvidenceState></td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

function IcebergTable({ selectedKey, onSelect, compare = false }: { selectedKey: string; onSelect(key: string): void; compare?: boolean }) {
  return (
    <div className="evidence-table-scroll">
      <table className={`evidence-table iceberg-table ${compare ? "is-compare" : ""}`}>
        <thead><tr><th>Manifest</th><th>Content</th><th className="numeric">Files</th><th className="numeric">Added</th><th className="numeric">Existing</th><th className="numeric">Deleted</th><th className="numeric">Rows</th><th>Partition Bounds</th><th>Scan State</th></tr></thead>
        <tbody>
          {icebergManifests.map((manifest) => (
            <tr key={manifest.id} className={selectedKey === manifest.id ? "is-selected" : ""} tabIndex={0} aria-selected={selectedKey === manifest.id} onClick={() => onSelect(manifest.id)}>
              <td><strong>{manifest.id}</strong><small>spec 3 · seq 8472</small></td>
              <td><EvidenceState tone={manifest.content === "deletes" ? "warning" : "neutral"}>{manifest.content}</EvidenceState></td>
              <td className="numeric">{manifest.files}</td><td className="numeric">{manifest.added}</td><td className="numeric">{manifest.existing}</td><td className="numeric">{manifest.deleted}</td><td className="numeric">{manifest.rows}</td><td>{manifest.partitions}</td><td><EvidenceState tone={manifest.state === "Pruned" ? "muted" : "positive"}>{manifest.state}</EvidenceState></td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function PostgresTable({ selectedKey, onSelect, compare = false }: { selectedKey: string; onSelect(key: string): void; compare?: boolean }) {
  return (
    <div className="evidence-table-scroll">
      <table className={`evidence-table postgres-table ${compare ? "is-compare" : ""}`}>
        <thead><tr><th>Schema</th><th>Relation</th><th>Kind</th><th className="numeric">Rows</th><th className="numeric">Table Size</th><th className="numeric">Index Size</th><th className="numeric">Total Size</th><th>Tablespace</th></tr></thead>
        <tbody>
          {postgresRelations.map((relation) => (
            <tr key={relation.id} className={selectedKey === relation.id ? "is-selected" : ""} tabIndex={0} aria-selected={selectedKey === relation.id} onClick={() => onSelect(relation.id)}>
              <td>{relation.schema}</td><td><strong>{relation.name}</strong><small>OID {relation.name === "orders" ? "16421" : "—"}</small></td><td>{relation.kind}</td><td className="numeric"><span className="estimate">{relation.rows}</span></td><td className="numeric">{relation.tableSize}</td><td className="numeric">{relation.indexSize}</td><td className="numeric">{relation.totalSize}</td><td>{relation.tablespace}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Coverage({ value }: { value: number }) {
  return <span className="coverage"><i style={{ width: `${value * 100}%` }} /><em>{Math.round(value * 100)}%</em></span>;
}

function EvidenceState({ tone, children }: { tone: "positive" | "warning" | "neutral" | "muted"; children: ReactNode }) {
  return <span className={`evidence-state is-${tone}`}>{children}</span>;
}

function EvidenceInspector({ sourceId, selectedKey }: { sourceId: SourceId; selectedKey: string }) {
  const rows = inspectorRows(sourceId, selectedKey);
  return (
    <aside className="evidence-inspector">
      <PanelTitle title="Inspector" actions={<><ToolbarButton icon="pin" label="Pin inspector" compact /><ToolbarButton icon="more" label="Inspector actions" compact /></>} />
      <div className="inspector-scroll">
        <InspectorSection title="IDENTITY" rows={rows.identity} />
        <InspectorSection title="PHYSICAL EVIDENCE" rows={rows.physical} mono />
        <InspectorSection title="PROVENANCE" rows={rows.provenance} />
        <section className="inspector-note"><Icon name="link" /><div><strong>Revision-bound evidence</strong><p>Selection belongs to {sourceById[sourceId].revision}. It is not a content digest.</p></div></section>
      </div>
    </aside>
  );
}

function InspectorSection({ title, rows, mono = false }: { title: string; rows: Array<[string, string]>; mono?: boolean }) {
  return (
    <section className={`inspector-section ${mono ? "is-mono" : ""}`}>
      <h3>{title}</h3>
      <dl>{rows.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>
    </section>
  );
}

function PlanEvidence({
  stage,
  onStage,
  representation,
  onRepresentation,
}: {
  stage: PlanStage;
  onStage(value: PlanStage): void;
  representation: PlanRepresentation;
  onRepresentation(value: PlanRepresentation): void;
}) {
  const heading = representation === "map" ? "Operator map" : representation === "profile" ? "Execution profile" : "Authoritative plan text";
  const description = representation === "text" ? "Exact DataFusion evidence" : "Derived visual · raw text remains authoritative";
  return (
    <div className="plan-evidence">
      <div className="plan-evidence__header"><strong>{heading}</strong><span>{description}</span><i /><div className="plan-control-cluster"><PlanRepresentationTabs representation={representation} onRepresentation={onRepresentation} /><PlanStageTabs stage={stage} onStage={onStage} /></div></div>
      <PlanSurface stage={stage} representation={representation} />
    </div>
  );
}

function PlanRepresentationTabs({ representation, onRepresentation }: { representation: PlanRepresentation; onRepresentation(value: PlanRepresentation): void }) {
  return (
    <div className="plan-representation-tabs" role="tablist" aria-label="Plan representation">
      {planRepresentationOptions.map((option) => <button key={option.value} className={option.value === representation ? "is-active" : ""} type="button" role="tab" aria-selected={option.value === representation} tabIndex={option.value === representation ? 0 : -1} onClick={() => onRepresentation(option.value)} onKeyDown={(event) => handleTabListKey(event, planRepresentationOptions.map((item) => item.value), representation, onRepresentation)}>{option.label}</button>)}
    </div>
  );
}

function PlanStageTabs({ stage, onStage }: { stage: PlanStage; onStage(value: PlanStage): void }) {
  const values = planStageOptions.map((option) => option.value);
  return (
    <div className="plan-stage-tabs" role="tablist" aria-label="Plan stage">
      {planStageOptions.map((option) => <button key={option.value} className={option.value === stage ? "is-active" : ""} type="button" role="tab" aria-selected={option.value === stage} tabIndex={option.value === stage ? 0 : -1} onClick={() => onStage(option.value)} onKeyDown={(event) => handleTabListKey(event, values, stage, onStage)}>{option.label}</button>)}
    </div>
  );
}

function PlanSurface({ stage, representation, compact = false }: { stage: PlanStage; representation: PlanRepresentation; compact?: boolean }) {
  if (representation === "text") return <PlanText stage={stage} compact={compact} />;
  if (representation === "profile" && stage !== "physical.executed") {
    return (
      <div className="empty-plan">
        <Icon name="plan" />
        <strong>No actual observations in this Artifact</strong>
        <p>Profile remains tied to captured metrics. Choose Physical · executed or inspect Map / Raw.</p>
        <span>NO PROFILE PROJECTION · STATIC MOCK</span>
      </div>
    );
  }
  const nodes = planVisualNodes[stage];
  const executed = stage === "physical.executed";
  return (
    <section className={`plan-visual-surface ${compact ? "is-compact" : ""}`} role="tabpanel" aria-label={`${planStageLabel(stage)} ${representation} view`}>
      <div className="plan-run-summary">
        <span><strong>{nodes.length}</strong> operators</span>
        <span><strong>{planStageLabel(stage)}</strong></span>
        {executed && <span><strong>1.842 s</strong> Run context</span>}
        {executed && <span><strong>9.14 GiB</strong> read</span>}
        <i />
        <em>DERIVED VISUAL · STATIC MOCK</em>
      </div>
      {representation === "map" ? <PlanMap stage={stage} compact={compact} /> : <PlanProfile stage={stage} compact={compact} />}
    </section>
  );
}

function PlanMap({ stage, compact }: { stage: PlanStage; compact: boolean }) {
  const nodes = planVisualNodes[stage];
  const [selectedId, setSelectedId] = useState(nodes[0].id);
  const selected = nodes.find((node) => node.id === selectedId) ?? nodes[0];

  return (
    <div className={`plan-map ${compact ? "is-compact" : ""}`}>
      <div className="plan-map__viewport" aria-label={`${planStageLabel(stage)} operator map`}>
        <div className="plan-map__lanes">
          {planLanes.map((lane) => {
            const laneNodes = nodes.filter((node) => node.lane === lane.id);
            return (
              <section key={lane.id} className={`plan-lane plan-lane--${lane.id}`}>
                <header><span>{lane.label}</span><small>{lane.description}</small><em>{laneNodes.length}</em></header>
                <div className="plan-lane__nodes">
                  {laneNodes.map((node) => <PlanNodeCard key={node.id} node={node} selected={node.id === selected.id} tabIndex={node.id === selected.id ? 0 : -1} onSelect={() => setSelectedId(node.id)} onKeyDown={(event) => handlePlanNodeKey(event, nodes, nodes.findIndex((item) => item.id === node.id), setSelectedId, ".plan-map__lanes")} />)}
                </div>
              </section>
            );
          })}
        </div>
      </div>
      {!compact && <PlanNodeDetails node={selected} stage={stage} />}
    </div>
  );
}

function PlanNodeCard({ node, selected, tabIndex, onSelect, onKeyDown }: { node: PlanVisualNode; selected: boolean; tabIndex: number; onSelect(): void; onKeyDown(event: ReactKeyboardEvent<HTMLButtonElement>): void }) {
  return (
    <button
      className={`plan-node plan-node--${node.kind} ${selected ? "is-selected" : ""}`}
      type="button"
      aria-pressed={selected}
      aria-label={`${node.title}, ${node.output}, ${node.primaryMetric}`}
      data-plan-node-id={node.id}
      tabIndex={tabIndex}
      onClick={onSelect}
      onKeyDown={onKeyDown}
      style={{ "--heat": `${node.heat}%` } as CSSProperties}
    >
      <span className="plan-node__icon"><Icon name={planNodeIcon(node.kind)} /></span>
      <span className="plan-node__copy"><strong>{node.title}</strong><small>{node.subtitle}</small></span>
      <span className="plan-node__metrics"><strong>{node.primaryMetric}</strong><small>{node.output}</small></span>
      <i className="plan-node__heat"><span /></i>
    </button>
  );
}

function PlanProfile({ stage, compact }: { stage: PlanStage; compact: boolean }) {
  const nodes = [...planVisualNodes[stage]].sort((left, right) => left.sourceLine - right.sourceLine);
  const [selectedId, setSelectedId] = useState(nodes[0].id);
  const selected = nodes.find((node) => node.id === selectedId) ?? nodes[0];

  return (
    <div className={`plan-profile ${compact ? "is-compact" : ""}`}>
      <div className="plan-profile__table" role="tree" aria-label={`${planStageLabel(stage)} operator profile`}>
        <div className="plan-profile__header"><span>Operator tree</span><span>Output</span><span>Primary</span><span>Evidence</span></div>
        <div className="plan-profile__rows">
          {nodes.map((node) => (
            <button
              key={node.id}
              className={`plan-profile__row plan-node--${node.kind} ${node.id === selected.id ? "is-selected" : ""}`}
              type="button"
              role="treeitem"
              aria-level={node.sourceLine}
              aria-selected={node.id === selected.id}
              data-plan-node-id={node.id}
              tabIndex={node.id === selected.id ? 0 : -1}
              onClick={() => setSelectedId(node.id)}
              onKeyDown={(event) => handlePlanNodeKey(event, nodes, nodes.findIndex((item) => item.id === node.id), setSelectedId, ".plan-profile__rows")}
              style={{ "--depth": Math.max(0, node.sourceLine - 1), "--heat": `${node.heat}%` } as CSSProperties}
            >
              <span className="plan-profile__operator"><i /><Icon name={planNodeIcon(node.kind)} /><strong>{node.title}</strong><small>{node.subtitle}</small></span>
              <span>{node.output}</span>
              <span className="plan-profile__metric"><strong>{node.primaryMetric}</strong><i><em /></i></span>
              <span>Raw · {String(node.sourceLine).padStart(2, "0")}</span>
            </button>
          ))}
        </div>
      </div>
      {!compact && <PlanNodeDetails node={selected} stage={stage} />}
    </div>
  );
}

function PlanNodeDetails({ node, stage }: { node: PlanVisualNode; stage: PlanStage }) {
  return (
    <aside className="plan-node-details" aria-live="polite">
      <header><span className={`plan-node-details__icon plan-node--${node.kind}`}><Icon name={planNodeIcon(node.kind)} /></span><div><strong>{node.title}</strong><small>{planStageLabel(stage)} projection</small></div></header>
      <p>{node.subtitle}</p>
      <dl><div><dt>Output</dt><dd>{node.output}</dd></div><div><dt>Primary</dt><dd>{node.primaryMetric}</dd></div><div><dt>Detail</dt><dd>{node.secondaryMetric}</dd></div></dl>
      <footer><Icon name="link" /><span>Raw evidence · line {String(node.sourceLine).padStart(2, "0")}</span></footer>
    </aside>
  );
}

function planNodeIcon(kind: PlanNodeKind): IconName {
  if (kind === "scan") return "file";
  if (kind === "filter") return "filter";
  if (kind === "aggregate") return "table";
  if (kind === "exchange") return "compare";
  if (kind === "project") return "columns";
  if (kind === "sort") return "runs";
  return "plan";
}

function handleTabListKey<T extends string>(event: ReactKeyboardEvent<HTMLButtonElement>, options: readonly T[], current: T, onChange: (value: T) => void) {
  let nextIndex: number | null = null;
  const currentIndex = options.indexOf(current);
  if (event.key === "ArrowLeft") nextIndex = (currentIndex - 1 + options.length) % options.length;
  if (event.key === "ArrowRight") nextIndex = (currentIndex + 1) % options.length;
  if (event.key === "Home") nextIndex = 0;
  if (event.key === "End") nextIndex = options.length - 1;
  if (nextIndex === null) return;
  event.preventDefault();
  event.stopPropagation();
  onChange(options[nextIndex]);
  const tabList = event.currentTarget.parentElement;
  window.requestAnimationFrame(() => tabList?.querySelectorAll<HTMLButtonElement>("[role='tab']")[nextIndex]?.focus());
}

function handlePlanNodeKey(event: ReactKeyboardEvent<HTMLButtonElement>, nodes: PlanVisualNode[], currentIndex: number, onSelect: (id: string) => void, containerSelector: string) {
  let nextIndex: number | null = null;
  if (event.key === "ArrowLeft" || event.key === "ArrowUp") nextIndex = Math.max(0, currentIndex - 1);
  if (event.key === "ArrowRight" || event.key === "ArrowDown") nextIndex = Math.min(nodes.length - 1, currentIndex + 1);
  if (event.key === "Home") nextIndex = 0;
  if (event.key === "End") nextIndex = nodes.length - 1;
  if (nextIndex === null || nextIndex === currentIndex) return;
  event.preventDefault();
  event.stopPropagation();
  const nextNode = nodes[nextIndex];
  onSelect(nextNode.id);
  const container = event.currentTarget.closest(containerSelector);
  window.requestAnimationFrame(() => container?.querySelector<HTMLButtonElement>(`[data-plan-node-id='${nextNode.id}']`)?.focus());
}

function PlanText({ stage, compact = false }: { stage: PlanStage; compact?: boolean }) {
  const text = mockQueryResult.planEvidence.artifacts.find(
    (artifact) => artifact.phase.nativeId === stage,
  )?.raw.text ?? "";
  const lines = text.split("\n");
  return (
    <pre className={`plan-text ${compact ? "is-compact" : ""}`}>
      {lines.map((line, index) => <span key={`${index}-${line}`}><i>{String(index + 1).padStart(2, "0")}</i><code>{highlightPlanLine(line)}</code></span>)}
    </pre>
  );
}

function highlightPlanLine(line: string) {
  const match = line.match(/^(\s*)([A-Za-z]+(?:Exec)?)(.*)$/);
  if (!match) return line;
  return <>{match[1]}<b>{match[2]}</b>{match[3]}</>;
}

function QueryEvidence() {
  return <pre className="query-evidence"><code>{mockQueryResult.sql}</code></pre>;
}

function QueryResults() {
  return (
    <div className="query-results"><table><thead><tr>{mockQueryResult.columns.map((column) => <th key={column.name}>{column.name}<small>{column.type}</small></th>)}</tr></thead><tbody>{mockQueryResult.rows.slice(0, 7).map((row, rowIndex) => <tr key={rowIndex}>{row.map((cell, cellIndex) => <td key={cellIndex}>{String(cell)}</td>)}</tr>)}</tbody></table></div>
  );
}

function BatchEvidence() {
  return (
    <div className="query-results"><table><thead><tr><th>Batch</th><th>Partition</th><th>Sequence</th><th>Rows</th><th>Columns</th><th>Logical bytes</th><th>Nulls</th><th>Layout</th></tr></thead><tbody>{mockQueryResult.batches.slice(0, 8).map((batch) => <tr key={batch.id}><td>{batch.id}</td><td>{batch.partition}</td><td>{batch.sequence}</td><td>{batch.rows}</td><td>{batch.columns}</td><td>{formatBytes(batch.logicalBytes)}</td><td>{batch.nullCount}</td><td>{batch.layoutSignature}</td></tr>)}</tbody></table></div>
  );
}

function EmptyPlan({ source }: { source: SourceDefinition }) {
  return <div className="empty-plan"><Icon name="plan" /><strong>No matching Target Binding for this mock Document</strong><p>{source.format} remains format-native here; the prototype does not invent Plan evidence.</p><span>STATIC MOCK SOURCE</span></div>;
}

function SchemaEvidence({ selected, onSelect }: { selected: string; onSelect(value: string): void }) {
  const fields = flattenSchema(mockOverview.schema);
  return (
    <div className="evidence-table-scroll"><table className="evidence-table schema-table"><thead><tr><th>Field Path</th><th>Logical Type</th><th>Physical Type</th><th>Nullable</th><th>Repetition</th><th>Statistics</th><th>Indexes</th></tr></thead><tbody>{fields.map((field) => <tr key={field.path} className={field.name === selected ? "is-selected" : ""} tabIndex={0} aria-selected={field.name === selected} onClick={() => onSelect(field.name)}><td style={{ paddingLeft: `${12 + field.depth * 18}px` }}><strong>{field.name}</strong><small>{field.path}</small></td><td><code>{field.logicalType}</code></td><td><code>{field.physicalType}</code></td><td>{field.repetition === "OPTIONAL" ? "Yes" : "No"}</td><td><EvidenceState tone={field.repetition === "OPTIONAL" ? "warning" : "neutral"}>{field.repetition}</EvidenceState></td><td><Coverage value={field.name === "dropoff_at" ? 0.86 : 1} /></td><td>{field.name === "payment" ? "NotLoaded" : "Loaded"}</td></tr>)}</tbody></table></div>
  );
}

function PinnedReference({ sourceId, selectedKey }: { sourceId: SourceId; selectedKey: string }) {
  const source = sourceById[sourceId];
  const rows = inspectorRows(sourceId, selectedKey);
  return (
    <section className="pinned-reference">
      <div className="matrix-panel-title"><div><Icon name="pin" /><strong>Pinned Reference</strong><span>Revision-scoped native focus</span></div><span className="static-mock-label">STATIC MOCK</span></div>
      <div className="reference-identity"><FormatBadge source={source} /><div><strong>{formatSelectionLabel(sourceId, selectedKey)}</strong><span>{source.format} · {source.revision}</span></div></div>
      <InspectorSection title="NATIVE IDENTITY" rows={rows.identity} mono />
      <InspectorSection title="CAPTURED EVIDENCE" rows={rows.physical.slice(0, 4)} mono />
      <section className="reference-comparison"><h3>COMPARISON STATE</h3><p><span>✓</span> Target Revision retained</p><p><span>✓</span> Native Kind retained</p><p className="is-warning"><span>!</span> No cross-format alignment inferred</p></section>
    </section>
  );
}

function FieldInspector({ field }: { field: string }) {
  return (
    <section className="field-inspector">
      <div className="matrix-panel-title"><div><Icon name="columns" /><strong>Column Chunk Inspector</strong><span>Row Group #0</span></div><ToolbarButton icon="more" label="Actions" compact /></div>
      <div className="field-inspector__identity"><span className="field-symbol">F</span><div><strong>{field}</strong><span>Timestamp(Microsecond, UTC) → INT64</span></div></div>
      <InspectorSection title="PHYSICAL EVIDENCE" rows={[["Codec", "ZSTD"], ["Encodings", "RLE · PLAIN"], ["Min", "2025-01-01 00:00:02Z"], ["Max", "2025-01-01 01:08:41Z"], ["Column Index", "NotLoaded"], ["Offset Index", "NotLoaded"], ["Bloom Filter", "NotPresent"]]} mono />
      <section className="inspector-note"><Icon name="link" /><div><strong>Source evidence</strong><p>Footer metadata · target rev 8f2a:35c1</p></div></section>
    </section>
  );
}

function FormatSelectionInspector({ sourceId, selectedKey }: { sourceId: SourceId; selectedKey: string }) {
  const source = sourceById[sourceId];
  const rows = inspectorRows(sourceId, selectedKey);
  return (
    <section className="field-inspector">
      <div className="matrix-panel-title"><div><Icon name="columns" /><strong>{source.format} Inspector</strong><span>Format-native focus</span></div><ToolbarButton icon="more" label="Actions" compact /></div>
      <div className="field-inspector__identity"><FormatBadge source={source} /><div><strong>{formatSelectionLabel(sourceId, selectedKey)}</strong><span>{source.revision}</span></div></div>
      <InspectorSection title="PHYSICAL EVIDENCE" rows={rows.physical} mono />
      <InspectorSection title="PROVENANCE" rows={rows.provenance} />
      <section className="inspector-note"><Icon name="link" /><div><strong>Native focus only</strong><p>No logical-field or cross-format equivalence is implied.</p></div></section>
    </section>
  );
}

function StatusBar({ items }: { items: string[] }) {
  return <footer className="status-bar">{items.map((item, index) => <span key={item} className={index === 0 ? "is-primary" : ""}>{item}</span>)}<i /><span>Prisena Prototype</span></footer>;
}

function Icon({ name }: { name: IconName }) {
  let glyph: ReactNode;
  switch (name) {
  case "arrow-left": glyph = <path d="m15 18-6-6 6-6" />; break;
  case "arrow-right": glyph = <path d="m9 18 6-6-6-6" />; break;
  case "chevron-down": glyph = <path d="m7 10 5 5 5-5" />; break;
  case "close": glyph = <><path d="m8 8 8 8" /><path d="m16 8-8 8" /></>; break;
  case "columns": glyph = <><rect x="3" y="4" width="18" height="16" rx="1" /><path d="M9 4v16M15 4v16" /></>; break;
  case "compare": glyph = <><path d="M7 7h13M17 4l3 3-3 3" /><path d="M17 17H4M7 14l-3 3 3 3" /></>; break;
  case "database": glyph = <><ellipse cx="12" cy="5" rx="8" ry="3" /><path d="M4 5v6c0 1.7 3.6 3 8 3s8-1.3 8-3V5" /><path d="M4 11v6c0 1.7 3.6 3 8 3s8-1.3 8-3v-6" /></>; break;
  case "explorer": glyph = <><path d="M4 5h6l2 2h8v12H4z" /><path d="M4 9h16" /></>; break;
  case "file": glyph = <><path d="M6 3h8l4 4v14H6z" /><path d="M14 3v5h5" /></>; break;
  case "filter": glyph = <path d="M4 5h16l-6 7v5l-4 2v-7z" />; break;
  case "layout": glyph = <><rect x="3" y="4" width="18" height="16" rx="2" /><path d="M9 4v16M9 11h12" /></>; break;
  case "link": glyph = <><path d="M10 13a5 5 0 0 0 7.1.1l2-2a5 5 0 0 0-7.1-7.1l-1.1 1.1" /><path d="M14 11a5 5 0 0 0-7.1-.1l-2 2A5 5 0 0 0 12 20l1.1-1.1" /></>; break;
  case "more": glyph = <><circle cx="5" cy="12" r="1" /><circle cx="12" cy="12" r="1" /><circle cx="19" cy="12" r="1" /></>; break;
  case "open": glyph = <><path d="M12 5v14M5 12h14" /></>; break;
  case "panel": glyph = <><rect x="3" y="4" width="18" height="16" rx="2" /><path d="M15 4v16" /></>; break;
  case "pin": glyph = <><path d="m9 4 6 0-1 5 3 3H7l3-3z" /><path d="M12 12v9" /></>; break;
  case "plan": glyph = <><circle cx="6" cy="5" r="2" /><circle cx="18" cy="12" r="2" /><circle cx="6" cy="19" r="2" /><path d="M8 5h4v7h4M8 19h4v-7" /></>; break;
  case "play": glyph = <path d="m8 5 11 7-11 7z" />; break;
  case "query": glyph = <><path d="M4 5h16M4 12h10M4 19h7" /><path d="m17 15 4 4M21 15l-4 4" /></>; break;
  case "runs": glyph = <><circle cx="12" cy="12" r="9" /><path d="m10 8 6 4-6 4z" /></>; break;
  case "schema": glyph = <><path d="M4 5h6v5H4zM14 14h6v5h-6zM14 5h6v5h-6zM4 14h6v5H4z" /><path d="M10 7.5h4M7 10v4M17 10v4M10 16.5h4" /></>; break;
  case "search": glyph = <><circle cx="10.5" cy="10.5" r="6.5" /><path d="m16 16 5 5" /></>; break;
  case "settings": glyph = <><circle cx="12" cy="12" r="3" /><path d="M19 12a7 7 0 0 0-.1-1l2-1.5-2-3.4-2.4 1A8 8 0 0 0 15 6l-.3-2.6h-4L10.4 6A8 8 0 0 0 8.5 7l-2.4-1-2 3.4 2 1.5A7 7 0 0 0 6 12c0 .4 0 .7.1 1l-2 1.5 2 3.4 2.4-1A8 8 0 0 0 10 18l.3 2.6h4L15 18a8 8 0 0 0 1.5-1.1l2.4 1 2-3.4-2-1.5c.1-.3.1-.6.1-1z" /></>; break;
  case "split": glyph = <><rect x="3" y="5" width="18" height="14" rx="1" /><path d="M12 5v14" /></>; break;
  case "table": glyph = <><rect x="3" y="4" width="18" height="16" rx="1" /><path d="M3 9h18M3 14h18M9 4v16" /></>; break;
  }
  return <svg className="mwp-icon" viewBox="0 0 24 24" aria-hidden="true">{glyph}</svg>;
}

function defaultViewTitle(sourceId: SourceId) {
  if (sourceId === "iceberg") return "Manifests";
  if (sourceId === "postgres") return "Catalog Relations";
  return "Row Groups";
}

function defaultSelection(sourceId: SourceId) {
  if (sourceId === "iceberg") return icebergManifests[0].id;
  if (sourceId === "postgres") return postgresRelations[0].id;
  return "rg:0";
}

function inspectorRows(
  sourceId: SourceId,
  selectedKey: string,
): {
  identity: Array<[string, string]>;
  physical: Array<[string, string]>;
  provenance: Array<[string, string]>;
} {
  if (sourceId === "iceberg") {
    const manifest = icebergManifests.find((item) => item.id === selectedKey) ?? icebergManifests[0];
    return {
      identity: [["Manifest", manifest.id], ["Content", manifest.content], ["Snapshot", "8472"], ["Spec ID", "3"]],
      physical: [["Files", String(manifest.files)], ["Added", String(manifest.added)], ["Existing", String(manifest.existing)], ["Deleted", String(manifest.deleted)], ["Rows", manifest.rows]],
      provenance: [["Ref", "main"], ["Snapshot", "8472"], ["Metadata", "v8472.metadata.json"], ["Completeness", "Proposed adapter"]],
    };
  }
  if (sourceId === "postgres") {
    const relation = postgresRelations.find((item) => item.id === selectedKey) ?? postgresRelations[0];
    return {
      identity: [["Relation", relation.id], ["Kind", relation.kind], ["OID", relation.name === "orders" ? "16421" : "Unavailable"], ["Persistence", "Permanent"]],
      physical: [["Rows", relation.rows], ["Table", relation.tableSize], ["Indexes", relation.indexSize], ["Total", relation.totalSize], ["Tablespace", relation.tablespace]],
      provenance: [["Server", "analytics"], ["Observed", "2026-07-30 16:42:08"], ["Statistics", "Estimated"], ["Storage", "Capability-gated"]],
    };
  }
  const ordinal = Number(selectedKey.split(":")[1] ?? 0);
  const row = mockRowGroups[ordinal] ?? mockRowGroups[0];
  return {
    identity: [["Row Group", `#${row.ordinal}`], ["Node", `row-group:${row.ordinal}`], ["Revision", mockOverview.sourceRevision], ["Columns", String(row.columns)]],
    physical: [["Rows", integerFormatter.format(row.rows)], ["Compressed", formatBytes(row.compressedBytes)], ["Uncompressed", formatBytes(row.uncompressedBytes)], ["Ratio", `${(row.uncompressedBytes / row.compressedBytes).toFixed(2)}×`], ["File offset", formatBytes(row.offset)]],
    provenance: [["Adapter", "parquet-rs"], ["Source", "Footer metadata"], ["Indexes", row.ordinal === 3 ? "18/20 columns" : "20/20 columns"], ["Bloom", "NotPresent"]],
  };
}

function flattenSchema(schema: typeof mockOverview.schema) {
  const rows: Array<{ name: string; path: string; logicalType: string; physicalType: string; repetition: string; depth: number }> = [];
  const walk = (fields: typeof mockOverview.schema, prefix: string, depth: number) => {
    fields.forEach((field) => {
      const path = prefix ? `${prefix}.${field.name}` : field.name;
      rows.push({ name: field.name, path, logicalType: field.logicalType, physicalType: field.physicalType, repetition: field.repetition, depth });
      if (field.children) walk(field.children, path, depth + 1);
    });
  };
  walk(schema, "", 0);
  return rows;
}

function formatBytes(value: number) {
  if (value >= 1024 ** 3) return `${(value / 1024 ** 3).toFixed(2)} GiB`;
  if (value >= 1024 ** 2) return `${(value / 1024 ** 2).toFixed(2)} MiB`;
  if (value >= 1024) return `${(value / 1024).toFixed(1)} KiB`;
  return `${value} B`;
}

function beginComparisonResize(
  event: ReactPointerEvent<HTMLDivElement>,
  onResize: (percent: number) => void,
) {
  const workspace = event.currentTarget.parentElement;
  if (!workspace) return;
  event.preventDefault();
  const bounds = workspace.getBoundingClientRect();
  const update = (clientX: number) => {
    const percent = ((clientX - bounds.left) / bounds.width) * 100;
    onResize(Math.min(72, Math.max(28, percent)));
  };
  const handleMove = (moveEvent: PointerEvent) => update(moveEvent.clientX);
  const handleUp = () => {
    window.removeEventListener("pointermove", handleMove);
    window.removeEventListener("pointerup", handleUp);
  };
  window.addEventListener("pointermove", handleMove);
  window.addEventListener("pointerup", handleUp, { once: true });
  update(event.clientX);
}

function writeSourceDrag(
  event: ReactDragEvent<HTMLElement>,
  sourceId: SourceId,
  onDragStart: (sourceId: SourceId) => void,
) {
  event.dataTransfer.effectAllowed = "copyMove";
  event.dataTransfer.setData("application/x-prisena-source", sourceId);
  event.dataTransfer.setData("text/plain", sourceId);
  onDragStart(sourceId);
}

function readSourceDrag(event: ReactDragEvent<HTMLElement>): SourceId | null {
  const value = event.dataTransfer.getData("application/x-prisena-source")
    || event.dataTransfer.getData("text/plain");
  return value === "parquet" || value === "iceberg" || value === "postgres"
    ? value
    : null;
}

function formatSelectionLabel(sourceId: SourceId, selectedKey: string) {
  if (sourceId === "parquet") {
    if (!selectedKey.startsWith("rg:")) return selectedKey;
    return `Row Group #${selectedKey.split(":")[1] ?? "0"}`;
  }
  if (sourceId === "iceberg") return selectedKey;
  return selectedKey;
}

function workspaceContextLabel(variant: VariantKey, workspace: PrototypeWorkspaceState) {
  if (variant === "B") {
    return `${sourceById[workspace.comparisonLeftSourceId].format} A · ${sourceById[workspace.comparisonRightSourceId].format} B`;
  }
  if (variant === "C") {
    return `${sourceById[workspace.observatorySourceId].format} focus · ${sourceById[workspace.pinnedSourceId].format} pinned`;
  }
  return workspace.secondarySourceId
    ? `${sourceById[workspace.activeSourceId].format} + ${sourceById[workspace.secondarySourceId].format} independent Panes`
    : `${sourceById[workspace.activeSourceId].format} Document`;
}

function recordScope(sourceId: SourceId) {
  if (sourceId === "parquet") return "128,420,916 exact";
  if (sourceId === "iceberg") return "128,420,916 snapshot";
  return "42.8M estimate";
}

function organizationScope(sourceId: SourceId) {
  if (sourceId === "parquet") return "320 Row Groups";
  if (sourceId === "iceberg") return "24 Manifests · 6,412 files";
  return "Partitions · heap/index forks";
}

function comparePaneSubtitle(sourceId: SourceId) {
  if (sourceId === "parquet") return "Native Parquet structure · revision-bound";
  if (sourceId === "iceberg") return "Snapshot 8472 · Manifests are not Row Groups";
  return "Catalog observation · estimates remain explicitly labeled";
}

function comparePaneScope(sourceId: SourceId) {
  if (sourceId === "parquet") return "1–100 of 320";
  if (sourceId === "iceberg") return "6 of 24";
  return "4 mock relations";
}

function readVariant(): VariantKey {
  const value = new URLSearchParams(window.location.search).get("variant")?.toUpperCase();
  return value === "B" || value === "C" ? value : "A";
}

function setVariantInUrl(variant: VariantKey) {
  const url = new URL(window.location.href);
  url.searchParams.set("variant", variant);
  window.history.replaceState({}, "", url);
}

function capitalize(value: string) {
  return value.charAt(0).toUpperCase() + value.slice(1);
}

function planStageLabel(stage: PlanStage) {
  return planStageOptions.find((option) => option.value === stage)?.label ?? stage;
}
