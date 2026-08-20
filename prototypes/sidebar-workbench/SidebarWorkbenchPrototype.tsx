// Three throwaway presentations of the accepted-next Workspace, switchable
// through ?variant=A|B|C. Variant A tests Workspace Roots + Explorer above
// Pane-local Tabs and their Tab Outlines. PROTOTYPE ONLY: every path, Revision,
// Run, and Scan Binding below is an in-memory fixture.

import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type DragEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
} from "react";

type VariantKey = "A" | "B" | "C";
type PaneId = "left" | "right";
type SourceId = "green" | "orders" | "trips" | "zones";
type RunStatus = "completed" | "failed" | null;
type PlanMode = "map" | "profile" | "raw";

type InspectionRoute =
  | "overview"
  | "schema"
  | "row-groups"
  | "row-group-12"
  | "column-vendor";

type QueryRoute =
  | "query"
  | "run"
  | "plans"
  | "artifact-logical"
  | "artifact-optimized"
  | "artifact-physical"
  | "artifact-executed"
  | "operator-scan"
  | "results"
  | "arrow-batches"
  | "batch-17";

interface SourceFixture {
  id: SourceId;
  name: string;
  path: string;
  revision: string;
  shortRevision: string;
  size: string;
  rows: string;
  rowGroups: number;
  columns: number;
  sampleRowGroup: number;
  sampleColumn: string;
  sampleRows: string;
  sampleCodec: "SNAPPY" | "ZSTD";
  sampleCompressed: string;
  sampleOffset: string;
}

interface RevisionFixture {
  revision: string;
  shortRevision: string;
}

interface QueryBindingsFixture {
  trips: RevisionFixture;
  zones: RevisionFixture;
}

interface InspectionTab {
  id: string;
  kind: "inspection";
  title: string;
  sourceId: SourceId;
  revision: string;
  shortRevision: string;
  route: InspectionRoute;
}

interface QueryTab {
  id: string;
  kind: "query";
  title: string;
  route: QueryRoute;
  sqlDraft: string;
  runStatus: RunStatus;
  runId: string | null;
  runSql: string | null;
  draftBindings: QueryBindingsFixture;
  runBindings: QueryBindingsFixture | null;
  planMode: PlanMode;
}

interface WorkspaceRootFixture {
  id: "lake" | "nyc";
  label: string;
  path: string;
  sourceIds: SourceId[];
}

type WorkTab = InspectionTab | QueryTab;

interface PaneState {
  left: string[];
  right: string[];
}

interface ActiveState {
  left: string | null;
  right: string | null;
}

interface RevealBacklink {
  inspectionTabId: string;
  queryTabId: string;
}

type IconName =
  | "arrow"
  | "batch"
  | "chevron"
  | "close"
  | "columns"
  | "file"
  | "folder"
  | "link"
  | "plan"
  | "plus"
  | "query"
  | "refresh"
  | "run"
  | "schema"
  | "table";

const variants: Array<{ key: VariantKey; name: string; stance: string }> = [
  { key: "A", name: "Workspace Explorer", stance: "Roots above Tabs · Outline below each Tab" },
  { key: "B", name: "Column Drilldown", stance: "Native depth stays visible" },
  { key: "C", name: "Evidence Deck", stance: "Query evidence reads as a flow" },
];

const sources: Record<SourceId, SourceFixture> = {
  green: {
    id: "green",
    name: "green_tripdata_2026-06.parquet",
    path: "/Users/you/Data/NYC/green_tripdata_2026-06.parquet",
    revision: "local-file:size=391817228;mtime=1785590410000000000",
    shortRevision: "r:5b4d…21",
    size: "373.7 MiB",
    rows: "4,108,226",
    rowGroups: 42,
    columns: 18,
    sampleRowGroup: 12,
    sampleColumn: "vendor_id",
    sampleRows: "100,000",
    sampleCodec: "SNAPPY",
    sampleCompressed: "36.9 KiB",
    sampleOffset: "98,202,114",
  },
  orders: {
    id: "orders",
    name: "orders_2026.parquet",
    path: "/Volumes/analytics/lake/orders_2026.parquet",
    revision: "local-file:size=80411091;mtime=1785585100000000000",
    shortRevision: "r:bb18…77",
    size: "76.7 MiB",
    rows: "1,204,881",
    rowGroups: 12,
    columns: 14,
    sampleRowGroup: 11,
    sampleColumn: "order_id",
    sampleRows: "100,407",
    sampleCodec: "ZSTD",
    sampleCompressed: "1.2 MiB",
    sampleOffset: "44,001,204",
  },
  trips: {
    id: "trips",
    name: "yellow_tripdata_2026-06.parquet",
    path: "/Users/you/Data/NYC/yellow_tripdata_2026-06.parquet",
    revision: "local-file:size=1830417724;mtime=1785589969000000000",
    shortRevision: "r:af10…92",
    size: "1.71 GiB",
    rows: "18,423,091",
    rowGroups: 184,
    columns: 19,
    sampleRowGroup: 12,
    sampleColumn: "vendor_id",
    sampleRows: "100,000",
    sampleCodec: "SNAPPY",
    sampleCompressed: "38.2 KiB",
    sampleOffset: "352,294,901",
  },
  zones: {
    id: "zones",
    name: "taxi_zone_lookup.parquet",
    path: "/Users/you/Data/NYC/taxi_zone_lookup.parquet",
    revision: "local-file:size=46211;mtime=1785587709000000000",
    shortRevision: "r:73c1…08",
    size: "45.1 KiB",
    rows: "265",
    rowGroups: 1,
    columns: 4,
    sampleRowGroup: 0,
    sampleColumn: "LocationID",
    sampleRows: "265",
    sampleCodec: "SNAPPY",
    sampleCompressed: "612 B",
    sampleOffset: "4",
  },
};

const workspaceRoots: Record<WorkspaceRootFixture["id"], WorkspaceRootFixture> = {
  nyc: {
    id: "nyc",
    label: "NYC Data",
    path: "/Users/you/Data/NYC",
    sourceIds: ["zones", "green", "trips"],
  },
  lake: {
    id: "lake",
    label: "Analytics Lake",
    path: "/Volumes/analytics/lake",
    sourceIds: ["orders"],
  },
};

const baseSourceRevisions: Record<SourceId, RevisionFixture> = {
  green: { revision: sources.green.revision, shortRevision: sources.green.shortRevision },
  orders: { revision: sources.orders.revision, shortRevision: sources.orders.shortRevision },
  trips: { revision: sources.trips.revision, shortRevision: sources.trips.shortRevision },
  zones: { revision: sources.zones.revision, shortRevision: sources.zones.shortRevision },
};

const baseQueryBindings: QueryBindingsFixture = {
  trips: baseSourceRevisions.trips,
  zones: baseSourceRevisions.zones,
};

const revenueSqlDraft = `SELECT z.zone, SUM(t.total_amount) AS revenue
FROM trips AS t
JOIN zones AS z ON t.location_id = z.location_id
GROUP BY z.zone
ORDER BY revenue DESC;`;

const scratchSqlDraft = `SELECT vendor_id, COUNT(*) AS trips
FROM trips
GROUP BY vendor_id
ORDER BY trips DESC;`;

const initialTabs: Record<string, WorkTab> = {
  "query-revenue": {
    id: "query-revenue",
    kind: "query",
    title: "Revenue by zone",
    route: "operator-scan",
    sqlDraft: revenueSqlDraft,
    runStatus: "completed",
    runId: "run-007",
    runSql: revenueSqlDraft,
    draftBindings: baseQueryBindings,
    runBindings: baseQueryBindings,
    planMode: "map",
  },
  "inspect-zones": {
    id: "inspect-zones",
    kind: "inspection",
    title: sources.zones.name,
    sourceId: "zones",
    revision: sources.zones.revision,
    shortRevision: sources.zones.shortRevision,
    route: "schema",
  },
  "inspect-trips": {
    id: "inspect-trips",
    kind: "inspection",
    title: sources.trips.name,
    sourceId: "trips",
    revision: sources.trips.revision,
    shortRevision: sources.trips.shortRevision,
    route: "column-vendor",
  },
  "query-scratch": {
    id: "query-scratch",
    kind: "query",
    title: "Scratch query",
    route: "query",
    sqlDraft: scratchSqlDraft,
    runStatus: null,
    runId: null,
    runSql: null,
    draftBindings: baseQueryBindings,
    runBindings: null,
    planMode: "map",
  },
};

const inspectionRoutes: InspectionRoute[] = [
  "overview",
  "schema",
  "row-groups",
  "row-group-12",
  "column-vendor",
];

const queryRoutes: QueryRoute[] = [
  "query",
  "run",
  "plans",
  "artifact-logical",
  "artifact-optimized",
  "artifact-physical",
  "artifact-executed",
  "operator-scan",
  "results",
  "arrow-batches",
  "batch-17",
];

const isDevelopment = Boolean(
  (import.meta as ImportMeta & { env?: { DEV?: boolean } }).env?.DEV,
);

export function SidebarWorkbenchPrototype({ app }: { app: ReactNode }) {
  const [variant, setVariant] = useState<VariantKey>(readVariant);
  const [tabs, setTabs] = useState<Record<string, WorkTab>>(initialTabs);
  const [paneTabs, setPaneTabs] = useState<PaneState>({
    left: ["query-revenue", "inspect-zones"],
    right: ["inspect-trips", "query-scratch"],
  });
  const [active, setActive] = useState<ActiveState>({
    left: "query-revenue",
    right: "inspect-trips",
  });
  const [focusedPane, setFocusedPane] = useState<PaneId>("left");
  const [draggedTabId, setDraggedTabId] = useState<string | null>(null);
  const [draggedSourceId, setDraggedSourceId] = useState<SourceId | null>(null);
  const [revealBacklink, setRevealBacklink] = useState<RevealBacklink | null>(null);
  const [rootIds, setRootIds] = useState<WorkspaceRootFixture["id"][]>(["nyc"]);
  const [liveRevisions, setLiveRevisions] = useState<Record<SourceId, RevisionFixture>>(
    baseSourceRevisions,
  );
  const [outlineOpen, setOutlineOpen] = useState<Record<PaneId, boolean>>({
    left: false,
    right: false,
  });
  const [nextTabNumber, setNextTabNumber] = useState(2);
  const [nextRunNumber, setNextRunNumber] = useState(8);

  const visiblePanes = useMemo(
    () => (["left", "right"] as PaneId[]).filter((paneId) => paneTabs[paneId].length > 0),
    [paneTabs],
  );

  const focusedTabId = active[focusedPane] ?? active[otherPane(focusedPane)];
  const focusedTab = focusedTabId ? tabs[focusedTabId] : undefined;

  const selectVariant = useCallback((next: VariantKey) => {
    setVariant(next);
    setOutlineOpen({ left: false, right: false });
    writeVariant(next);
  }, []);

  const moveVariant = useCallback((offset: number) => {
    const current = variants.findIndex((item) => item.key === variant);
    const next = (current + offset + variants.length) % variants.length;
    selectVariant(variants[next].key);
  }, [selectVariant, variant]);

  useEffect(() => {
    const onPopState = () => setVariant(readVariant());
    window.addEventListener("popstate", onPopState);
    return () => window.removeEventListener("popstate", onPopState);
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      if (isEditableTarget(event.target)) return;
      if (event.key === "ArrowLeft") {
        event.preventDefault();
        moveVariant(-1);
      } else if (event.key === "ArrowRight") {
        event.preventDefault();
        moveVariant(1);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [moveVariant]);

  const selectTab = (paneId: PaneId, tabId: string) => {
    setActive((current) => ({ ...current, [paneId]: tabId }));
    setFocusedPane(paneId);
    setOutlineOpen((current) => current[paneId]
      ? { ...current, [paneId]: false }
      : current);
  };

  const navigate = (tabId: string, route: InspectionRoute | QueryRoute) => {
    setTabs((current) => {
      const tab = current[tabId];
      if (!tab) return current;
      if (tab.kind === "inspection" && inspectionRoutes.includes(route as InspectionRoute)) {
        return { ...current, [tabId]: { ...tab, route: route as InspectionRoute } };
      }
      if (tab.kind === "query" && canNavigateQuery(tab, route as QueryRoute)) {
        return { ...current, [tabId]: { ...tab, route: route as QueryRoute } };
      }
      return current;
    });
  };

  const moveTab = (tabId: string, targetPane: PaneId) => {
    const sourcePane = findPaneForTab(paneTabs, tabId);
    if (!sourcePane || sourcePane === targetPane) {
      if (sourcePane) selectTab(sourcePane, tabId);
      return;
    }
    const sourceRemaining = paneTabs[sourcePane].filter((id) => id !== tabId);
    const targetTabs = [...paneTabs[targetPane], tabId];
    setPaneTabs({
      ...paneTabs,
      [sourcePane]: sourceRemaining,
      [targetPane]: targetTabs,
    });
    setActive((current) => ({
      ...current,
      [sourcePane]: current[sourcePane] === tabId ? (sourceRemaining[0] ?? null) : current[sourcePane],
      [targetPane]: tabId,
    }));
    setFocusedPane(targetPane);
    setOutlineOpen((current) => ({
      ...current,
      [sourcePane]: false,
      [targetPane]: false,
    }));
    setDraggedTabId(null);
  };

  const closeTab = (tabId: string) => {
    const paneId = findPaneForTab(paneTabs, tabId);
    if (!paneId) return;
    const remaining = paneTabs[paneId].filter((id) => id !== tabId);
    setPaneTabs({ ...paneTabs, [paneId]: remaining });
    setActive((current) => ({
      ...current,
      [paneId]: current[paneId] === tabId ? (remaining[0] ?? null) : current[paneId],
    }));
    setTabs((current) => {
      const next = { ...current };
      delete next[tabId];
      return next;
    });
    setRevealBacklink((current) => (
      current && (current.inspectionTabId === tabId || current.queryTabId === tabId)
        ? null
        : current
    ));
    setOutlineOpen((current) => current[paneId]
      ? { ...current, [paneId]: false }
      : current);
    if (remaining.length === 0) setFocusedPane(otherPane(paneId));
  };

  const revealTripsRevision = (queryTabId: string) => {
    const queryTab = tabs[queryTabId];
    if (!queryTab || queryTab.kind !== "query" || !queryTab.runBindings) return;
    const runBinding = queryTab.runBindings.trips;
    const match = Object.values(tabs).find(
      (tab): tab is InspectionTab => tab.kind === "inspection"
        && tab.sourceId === "trips"
        && tab.revision === runBinding.revision,
    );
    if (match) {
      const paneId = findPaneForTab(paneTabs, match.id) ?? "right";
      selectTab(paneId, match.id);
      navigate(match.id, "overview");
      setRevealBacklink({ inspectionTabId: match.id, queryTabId });
      return;
    }
    const id = `inspect-trips-reveal-${nextTabNumber}`;
    const targetPane = otherPane(focusedPane);
    const newTab: InspectionTab = {
      id,
      kind: "inspection",
      title: sources.trips.name,
      sourceId: "trips",
      revision: runBinding.revision,
      shortRevision: runBinding.shortRevision,
      route: "overview",
    };
    setTabs((current) => ({ ...current, [id]: newTab }));
    setPaneTabs((current) => ({ ...current, [targetPane]: [...current[targetPane], id] }));
    setActive((current) => ({ ...current, [targetPane]: id }));
    setFocusedPane(targetPane);
    setOutlineOpen((current) => ({ ...current, [targetPane]: false }));
    setRevealBacklink({ inspectionTabId: id, queryTabId });
    setNextTabNumber((value) => value + 1);
  };

  const returnToQuery = (queryTabId: string) => {
    const paneId = findPaneForTab(paneTabs, queryTabId);
    if (!paneId || !tabs[queryTabId]) {
      setRevealBacklink(null);
      return;
    }
    selectTab(paneId, queryTabId);
    navigate(queryTabId, "operator-scan");
  };

  const openLatestRevision = (tab: InspectionTab) => {
    const paneId = findPaneForTab(paneTabs, tab.id) ?? focusedPane;
    const id = `${tab.id}-revision-${nextTabNumber}`;
    const source = sources[tab.sourceId];
    const nextRevision: RevisionFixture = {
      revision: `${source.revision};generation=${nextTabNumber}`,
      shortRevision: `r:new…${nextTabNumber}`,
    };
    const newTab: InspectionTab = {
      ...tab,
      id,
      title: tab.title,
      revision: nextRevision.revision,
      shortRevision: nextRevision.shortRevision,
      route: "overview",
    };
    setLiveRevisions((current) => ({ ...current, [tab.sourceId]: nextRevision }));
    setTabs((current) => ({ ...current, [id]: newTab }));
    setPaneTabs((current) => ({ ...current, [paneId]: [...current[paneId], id] }));
    setActive((current) => ({ ...current, [paneId]: id }));
    setFocusedPane(paneId);
    setOutlineOpen((current) => ({ ...current, [paneId]: false }));
    setNextTabNumber((value) => value + 1);
  };

  const openSourceFromExplorer = (
    sourceId: SourceId,
    targetPane: PaneId = focusedPane,
    forceNew = false,
  ) => {
    const source = sources[sourceId];
    const liveRevision = liveRevisions[sourceId];
    const exactMatches = Object.values(tabs).filter(
      (tab): tab is InspectionTab => tab.kind === "inspection"
        && tab.sourceId === sourceId
        && tab.revision === liveRevision.revision,
    );
    const existing = forceNew ? undefined : (
      exactMatches.find((tab) => active[targetPane] === tab.id)
      ?? exactMatches.find((tab) => findPaneForTab(paneTabs, tab.id) === targetPane)
      ?? exactMatches.find((tab) => active[otherPane(targetPane)] === tab.id)
      ?? exactMatches[0]
    );
    if (existing) {
      const paneId = findPaneForTab(paneTabs, existing.id) ?? targetPane;
      selectTab(paneId, existing.id);
      setDraggedSourceId(null);
      return;
    }

    const id = `inspect-${sourceId}-${nextTabNumber}`;
    const newTab: InspectionTab = {
      id,
      kind: "inspection",
      title: source.name,
      sourceId,
      revision: liveRevision.revision,
      shortRevision: liveRevision.shortRevision,
      route: "overview",
    };
    setTabs((current) => ({ ...current, [id]: newTab }));
    setPaneTabs((current) => ({ ...current, [targetPane]: [...current[targetPane], id] }));
    setActive((current) => ({ ...current, [targetPane]: id }));
    setFocusedPane(targetPane);
    setOutlineOpen((current) => ({ ...current, [targetPane]: false }));
    setDraggedSourceId(null);
    setNextTabNumber((value) => value + 1);
  };

  const addDemoRoot = () => {
    setRootIds((current) => current.includes("lake") ? current : [...current, "lake"]);
  };

  const newQuery = () => {
    const id = `query-untitled-${nextTabNumber}`;
    const newTab: QueryTab = {
      id,
      kind: "query",
      title: `Untitled query ${nextTabNumber}`,
      route: "query",
      sqlDraft: scratchSqlDraft,
      runStatus: null,
      runId: null,
      runSql: null,
      draftBindings: {
        trips: { ...liveRevisions.trips },
        zones: { ...liveRevisions.zones },
      },
      runBindings: null,
      planMode: "map",
    };
    setTabs((current) => ({ ...current, [id]: newTab }));
    setPaneTabs((current) => ({ ...current, [focusedPane]: [...current[focusedPane], id] }));
    setActive((current) => ({ ...current, [focusedPane]: id }));
    setOutlineOpen((current) => ({ ...current, [focusedPane]: false }));
    setNextTabNumber((value) => value + 1);
  };

  const replaceRun = (tabId: string, status: Exclude<RunStatus, null>) => {
    const runId = `run-${String(nextRunNumber).padStart(3, "0")}`;
    setTabs((current) => {
      const tab = current[tabId];
      if (!tab || tab.kind !== "query") return current;
      return {
        ...current,
        [tabId]: {
          ...tab,
          runStatus: status,
          runId,
          runSql: tab.sqlDraft,
          runBindings: {
            trips: { ...tab.draftBindings.trips },
            zones: { ...tab.draftBindings.zones },
          },
          route: "run",
        },
      };
    });
    setNextRunNumber((value) => value + 1);
  };

  const updateSqlDraft = (tabId: string, sqlDraft: string) => {
    setTabs((current) => {
      const tab = current[tabId];
      if (!tab || tab.kind !== "query") return current;
      return { ...current, [tabId]: { ...tab, sqlDraft } };
    });
  };

  const updatePlanMode = (tabId: string, planMode: PlanMode) => {
    setTabs((current) => {
      const tab = current[tabId];
      if (!tab || tab.kind !== "query") return current;
      return { ...current, [tabId]: { ...tab, planMode } };
    });
  };

  const toggleOutline = (paneId: PaneId) => {
    setOutlineOpen((current) => ({ ...current, [paneId]: !current[paneId] }));
  };

  const moveFocusedTabToSide = () => {
    if (!focusedTabId) return;
    moveTab(focusedTabId, otherPane(focusedPane));
  };

  const model: WorkspaceModel = {
    tabs,
    paneTabs,
    active,
    focusedPane,
    focusedTab,
    focusedTabId: focusedTabId ?? null,
    visiblePanes,
    draggedTabId,
    draggedSourceId,
    revealBacklink,
    rootIds,
    liveRevisions,
    outlineOpen,
    onFocusPane: setFocusedPane,
    onSelectTab: selectTab,
    onNavigate: navigate,
    onMoveTab: moveTab,
    onCloseTab: closeTab,
    onDragTab: setDraggedTabId,
    onDragSource: setDraggedSourceId,
    onOpenSource: openSourceFromExplorer,
    onAddRoot: addDemoRoot,
    onNewQuery: newQuery,
    onReveal: revealTripsRevision,
    onReturnToQuery: returnToQuery,
    onOpenLatest: openLatestRevision,
    onReplaceRun: replaceRun,
    onUpdateSqlDraft: updateSqlDraft,
    onPlanMode: updatePlanMode,
    onToggleOutline: toggleOutline,
    onMoveFocusedToSide: moveFocusedTabToSide,
  };

  return (
    <div className={`sbp-root sbp-root--${variant.toLowerCase()}`}>
      <div className="sbp-app-host" aria-label="Existing browser-mock application chrome">
        {app}
      </div>
      <section className="sbp-stage" aria-label={`${variantName(variant)} prototype`}>
        {variant === "A" ? <VariantA model={model} /> : null}
        {variant === "B" ? <VariantB model={model} /> : null}
        {variant === "C" ? <VariantC model={model} /> : null}
      </section>
      {isDevelopment ? <PrototypeSwitcher variant={variant} onMove={moveVariant} /> : null}
    </div>
  );
}

interface WorkspaceModel {
  tabs: Record<string, WorkTab>;
  paneTabs: PaneState;
  active: ActiveState;
  focusedPane: PaneId;
  focusedTab: WorkTab | undefined;
  focusedTabId: string | null;
  visiblePanes: PaneId[];
  draggedTabId: string | null;
  draggedSourceId: SourceId | null;
  revealBacklink: RevealBacklink | null;
  rootIds: WorkspaceRootFixture["id"][];
  liveRevisions: Record<SourceId, RevisionFixture>;
  outlineOpen: Record<PaneId, boolean>;
  onFocusPane: (paneId: PaneId) => void;
  onSelectTab: (paneId: PaneId, tabId: string) => void;
  onNavigate: (tabId: string, route: InspectionRoute | QueryRoute) => void;
  onMoveTab: (tabId: string, paneId: PaneId) => void;
  onCloseTab: (tabId: string) => void;
  onDragTab: (tabId: string | null) => void;
  onDragSource: (sourceId: SourceId | null) => void;
  onOpenSource: (sourceId: SourceId, paneId?: PaneId, forceNew?: boolean) => void;
  onAddRoot: () => void;
  onNewQuery: () => void;
  onReveal: (queryTabId: string) => void;
  onReturnToQuery: (queryTabId: string) => void;
  onOpenLatest: (tab: InspectionTab) => void;
  onReplaceRun: (tabId: string, status: Exclude<RunStatus, null>) => void;
  onUpdateSqlDraft: (tabId: string, sqlDraft: string) => void;
  onPlanMode: (tabId: string, mode: PlanMode) => void;
  onToggleOutline: (paneId: PaneId) => void;
  onMoveFocusedToSide: () => void;
}

function VariantA({ model }: { model: WorkspaceModel }) {
  return (
    <div className="sbp-demo sbp-demo--a">
      <WorkspaceExplorer model={model} />
      <section className="sbp-workspace">
        <header className="sbp-workspace-bar">
          <span className="sbp-prototype-badge">THROWAWAY UI</span>
          <strong>{model.rootIds.length > 1 ? "Analytics Workspace" : "NYC Data Workspace"}</strong>
          <span className="sbp-workspace-state">
            Focused: {capitalize(model.focusedPane)} / {model.focusedTab?.title ?? "none"}
          </span>
          <button type="button" onClick={model.onMoveFocusedToSide} disabled={!model.focusedTabId}>
            <Icon name="columns" /> Move active to side
          </button>
        </header>
        <div className={`sbp-panes${model.visiblePanes.length === 1 ? " is-single" : ""}`}>
          {model.visiblePanes.map((paneId) => (
            <Pane key={paneId} paneId={paneId} model={model} withOutline />
          ))}
        </div>
      </section>
    </div>
  );
}

function WorkspaceExplorer({ model }: { model: WorkspaceModel }) {
  return (
    <aside className="sbp-workspace-explorer" aria-label="Workspace Explorer">
      <div className="sbp-activity-rail" aria-label="Workspace activities">
        <button type="button" className="is-active" aria-label="Explorer" aria-pressed="true"><Icon name="file" /></button>
      </div>
      <div className="sbp-explorer-panel">
        <header className="sbp-explorer-heading">
          <div><span>EXPLORER</span><strong>Workspace</strong></div>
          <button type="button" onClick={model.onNewQuery} aria-label="New Query"><Icon name="query" /></button>
          <button type="button" onClick={model.onAddRoot} aria-label="Add Workspace Root"><Icon name="plus" /></button>
        </header>
        <div className="sbp-explorer-roots">
          {model.rootIds.map((rootId) => {
            const root = workspaceRoots[rootId];
            return (
              <section className="sbp-explorer-root" key={root.id}>
                <header title={root.path}>
                  <Icon name="folder" />
                  <span><strong>{root.label}</strong><small>{root.path}</small></span>
                  <span className="sbp-root-kind">LOCAL</span>
                </header>
                <ul>
                  {root.sourceIds.map((sourceId) => {
                    const source = sources[sourceId];
                    const focused = model.focusedTab?.kind === "inspection"
                      && model.focusedTab.sourceId === sourceId
                      && model.focusedTab.revision === model.liveRevisions[sourceId].revision;
                    return (
                      <li className="sbp-explorer-file-row" key={sourceId}>
                        <button
                          type="button"
                          className={`sbp-explorer-file-primary${focused ? " is-focused" : ""}`}
                          title={`${source.path}\nLive Workspace entry; open Tabs remain Revision-bound.\nShift+Enter opens a fresh read to the other Pane.`}
                          draggable
                          aria-keyshortcuts="Shift+Enter"
                          onClick={() => model.onOpenSource(sourceId)}
                          onKeyDown={(event) => {
                            if (event.key === "Enter" && event.shiftKey) {
                              event.preventDefault();
                              model.onOpenSource(sourceId, otherPane(model.focusedPane), true);
                            }
                          }}
                          onDragStart={(event) => {
                            event.dataTransfer.effectAllowed = "copy";
                            event.dataTransfer.setData("application/x-prisena-source", sourceId);
                            model.onDragSource(sourceId);
                          }}
                          onDragEnd={() => model.onDragSource(null)}
                        >
                          <Icon name="file" />
                          <span><strong>{source.name}</strong><small>{source.size} · {source.rows} rows</small></span>
                        </button>
                        <button
                          type="button"
                          className="sbp-explorer-open-side"
                          aria-label={`Open ${source.name} as a fresh read in the other Pane`}
                          title="Open fresh to the other Pane"
                          onClick={() => model.onOpenSource(sourceId, otherPane(model.focusedPane), true)}
                        ><Icon name="columns" /></button>
                      </li>
                    );
                  })}
                </ul>
              </section>
            );
          })}
          {model.rootIds.includes("lake") ? null : (
            <button type="button" className="sbp-add-root" onClick={model.onAddRoot}>
              <Icon name="plus" /><span><strong>Add Workspace Root</strong><small>Demo: /Volumes/analytics/lake</small></span>
            </button>
          )}
        </div>
        <footer className="sbp-explorer-footer">
          <span>Discovery only</span>
          <small>Locations are live · Tabs own Revisions</small>
        </footer>
      </div>
    </aside>
  );
}

function VariantB({ model }: { model: WorkspaceModel }) {
  return (
    <WorkspaceShell
      model={model}
      variant="B"
      title="Column Drilldown"
      navigator={<ColumnNavigator model={model} />}
    />
  );
}

function VariantC({ model }: { model: WorkspaceModel }) {
  return (
    <WorkspaceShell
      model={model}
      variant="C"
      title="Evidence Deck"
      navigator={<DeckNavigator model={model} />}
    />
  );
}

function WorkspaceShell({
  model,
  navigator,
  variant,
  title,
}: {
  model: WorkspaceModel;
  navigator: ReactNode;
  variant: VariantKey;
  title: string;
}) {
  const route = model.focusedTab ? routeLabel(model.focusedTab) : "No active Tab";
  return (
    <div className={`sbp-demo sbp-demo--${variant.toLowerCase()}`}>
      <aside className="sbp-context-nav" aria-label="Context Navigator">
        <header className="sbp-context-nav__header">
          <span>CONTEXT NAVIGATOR</span>
          <strong>{model.focusedTab?.title ?? "No active Tab"}</strong>
          <small>{model.focusedTab ? `${kindLabel(model.focusedTab)} · ${route}` : "Select a Tab"}</small>
        </header>
        <div className="sbp-context-nav__body">{navigator}</div>
        <footer className="sbp-context-nav__footer">
          <span>Projection only</span>
          <small>Follows focused Pane · owns no lifecycle</small>
        </footer>
      </aside>

      <section className="sbp-workspace">
        <header className="sbp-workspace-bar">
          <span className="sbp-prototype-badge">THROWAWAY UI</span>
          <strong>{title}</strong>
          <span className="sbp-workspace-state">
            Focused: {capitalize(model.focusedPane)} / {model.focusedTab?.title ?? "none"}
          </span>
          <button type="button" onClick={model.onMoveFocusedToSide} disabled={!model.focusedTabId}>
            <Icon name="columns" /> Move active to side
          </button>
        </header>
        <div className={`sbp-panes${model.visiblePanes.length === 1 ? " is-single" : ""}`}>
          {model.visiblePanes.map((paneId) => (
            <Pane key={paneId} paneId={paneId} model={model} />
          ))}
        </div>
      </section>
    </div>
  );
}

function Pane({ paneId, model, withOutline = false }: { paneId: PaneId; model: WorkspaceModel; withOutline?: boolean }) {
  const tabIds = model.paneTabs[paneId];
  const activeTabId = model.active[paneId] ?? tabIds[0];
  const tab = activeTabId ? model.tabs[activeTabId] : undefined;
  const focused = model.focusedPane === paneId;
  const outlineId = `sbp-${paneId}-tab-outline`;

  const dropTab = (event: DragEvent<HTMLElement>) => {
    event.preventDefault();
    const transferredTabId = event.dataTransfer.getData("application/x-prisena-tab");
    const tabId = model.draggedTabId ?? (model.tabs[transferredTabId] ? transferredTabId : null);
    const transferredSourceId = event.dataTransfer.getData("application/x-prisena-source");
    const sourceId = model.draggedSourceId ?? (isSourceId(transferredSourceId) ? transferredSourceId : null);
    if (tabId) {
      model.onMoveTab(tabId, paneId);
    } else if (sourceId) {
      model.onOpenSource(sourceId, paneId, true);
    }
  };

  const navigateFromOutline = (route: InspectionRoute | QueryRoute) => {
    if (!tab) return;
    model.onFocusPane(paneId);
    model.onNavigate(tab.id, route);
    if (model.outlineOpen[paneId]) model.onToggleOutline(paneId);
  };

  const closePaneTab = (tabId: string, index: number) => {
    const focusTabId = tabId === activeTabId
      ? (tabIds[index + 1] ?? tabIds[index - 1] ?? null)
      : activeTabId;
    model.onCloseTab(tabId);
    if (focusTabId) {
      window.requestAnimationFrame(() => {
        document.getElementById(`sbp-tab-${paneId}-${focusTabId}`)?.focus();
      });
    }
  };

  const closeOutline = () => {
    if (!model.outlineOpen[paneId]) return;
    model.onToggleOutline(paneId);
    window.requestAnimationFrame(() => {
      document.querySelector<HTMLButtonElement>(`button[aria-controls="${outlineId}"]`)?.focus();
    });
  };

  return (
    <section
      className={`sbp-pane${focused ? " is-focused" : ""}`}
      aria-label={`${capitalize(paneId)} Pane`}
      onMouseDown={() => model.onFocusPane(paneId)}
      onKeyDown={(event) => {
        if (event.key === "Escape") closeOutline();
      }}
      onDragOver={(event) => {
        event.preventDefault();
        event.dataTransfer.dropEffect = model.draggedTabId ? "move" : "copy";
      }}
      onDrop={dropTab}
    >
      <div className="sbp-tab-strip" role="tablist" aria-label={`${capitalize(paneId)} Pane Tabs`}>
        {tabIds.map((tabId, index) => {
          const item = model.tabs[tabId];
          if (!item) return null;
          return (
            <div
              className={`sbp-work-tab${tabId === activeTabId ? " is-active" : ""}`}
              draggable
              key={tabId}
              role="presentation"
              onDragStart={(event) => {
                event.dataTransfer.effectAllowed = "move";
                event.dataTransfer.setData("application/x-prisena-tab", tabId);
                model.onDragTab(tabId);
              }}
              onDragEnd={() => model.onDragTab(null)}
            >
              <button
                type="button"
                role="tab"
                id={`sbp-tab-${paneId}-${tabId}`}
                aria-controls={`sbp-panel-${paneId}`}
                aria-selected={tabId === activeTabId}
                tabIndex={tabId === activeTabId ? 0 : -1}
                title={`${kindLabel(item)}: ${item.title}`}
                onClick={() => model.onSelectTab(paneId, tabId)}
                onKeyDown={(event) => onTabKeyDown(event, paneId, tabIds, index, model.onSelectTab)}
              >
                <span className={`sbp-tab-kind is-${item.kind}`}>{item.kind === "inspection" ? "I" : "Q"}</span>
                <span className="sbp-tab-copy">
                  <strong>{item.title}</strong>
                  <small>{item.kind === "inspection" ? item.shortRevision : runTabLabel(item)}</small>
                </span>
              </button>
              <button
                type="button"
                className="sbp-tab-close"
                aria-label={`Close ${item.title}`}
                onClick={() => closePaneTab(tabId, index)}
              >
                <Icon name="close" />
              </button>
            </div>
          );
        })}
        <span className="sbp-tab-drop-hint">drag here</span>
      </div>

      {tab ? (
        <>
          <div className="sbp-pane-routebar">
            {withOutline ? (
              <button
                type="button"
                className="sbp-outline-toggle"
                aria-controls={outlineId}
                aria-expanded={model.outlineOpen[paneId]}
                onClick={() => {
                  const opening = !model.outlineOpen[paneId];
                  model.onToggleOutline(paneId);
                  if (opening) {
                    window.requestAnimationFrame(() => {
                      document.querySelector<HTMLButtonElement>(`#${outlineId} button[aria-current="location"]`)?.focus();
                    });
                  }
                }}
              >
                <Icon name="columns" /> Outline
              </button>
            ) : null}
            <Breadcrumb tab={tab} onNavigate={(route) => model.onNavigate(tab.id, route)} />
          </div>
          <div
            className={`sbp-tab-workarea${withOutline ? " has-outline" : ""}${model.outlineOpen[paneId] ? " is-outline-open" : ""}`}
          >
            {withOutline ? (
              <aside className="sbp-tab-outline" id={outlineId} aria-label={`${tab.title} Tab Outline`}>
                <header><span>TAB OUTLINE</span><strong>{tab.title}</strong><small>{kindLabel(tab)} · subordinate navigation</small></header>
                <div><TabOutline tab={tab} onNavigate={navigateFromOutline} /></div>
                <footer><span>Projection only</span><small>Tab owns Route and evidence</small></footer>
              </aside>
            ) : null}
            <section
              className="sbp-pane-content"
              id={`sbp-panel-${paneId}`}
              role="tabpanel"
              aria-labelledby={`sbp-tab-${paneId}-${tab.id}`}
            >
              {tab.kind === "inspection" ? (
                <InspectionContent
                  tab={tab}
                  backlink={model.revealBacklink?.inspectionTabId === tab.id ? model.revealBacklink : null}
                  onNavigate={(route) => model.onNavigate(tab.id, route)}
                  onReturn={model.onReturnToQuery}
                  onOpenLatest={() => model.onOpenLatest(tab)}
                />
              ) : (
                <QueryContent
                  tab={tab}
                  planMode={tab.planMode}
                  onNavigate={(route) => model.onNavigate(tab.id, route)}
                  onPlanMode={(mode) => model.onPlanMode(tab.id, mode)}
                  onReveal={() => model.onReveal(tab.id)}
                  onReplaceRun={(status) => model.onReplaceRun(tab.id, status)}
                  onUpdateSqlDraft={(sqlDraft) => model.onUpdateSqlDraft(tab.id, sqlDraft)}
                />
              )}
            </section>
          </div>
          <footer className="sbp-pane-status">
            <span>{focused ? "Focused Pane" : "Visible Pane"}</span>
            <span>{kindLabel(tab)} owns {tab.kind === "inspection" ? "Revision + Route" : "Draft + Bindings + Run"}</span>
            <span>Move ≠ reread / rerun</span>
          </footer>
        </>
      ) : null}
    </section>
  );
}

function Breadcrumb({
  tab,
  onNavigate,
}: {
  tab: WorkTab;
  onNavigate: (route: InspectionRoute | QueryRoute) => void;
}) {
  const items = breadcrumbItems(tab);
  return (
    <nav className="sbp-breadcrumb" aria-label={`${tab.title} breadcrumb`}>
      {items.map((item, index) => (
        <span key={`${item.label}-${index}`}>
          {index > 0 ? <Icon name="chevron" /> : null}
          <button type="button" onClick={() => onNavigate(item.route)} aria-current={index === items.length - 1 ? "location" : undefined}>
            {item.label}
          </button>
        </span>
      ))}
    </nav>
  );
}

function TabOutline({ tab, onNavigate }: { tab: WorkTab; onNavigate: (route: InspectionRoute | QueryRoute) => void }) {
  const source = tab.kind === "inspection" ? sources[tab.sourceId] : null;
  return (
    <nav className="sbp-tree-nav" aria-label={`${tab.title} hierarchy`}>
      {tab.kind === "inspection" ? (
        <>
          <NavRow active={tab.route === "overview"} icon="file" label={tab.title} meta="Target root" depth={0} onClick={() => onNavigate("overview")} />
          <NavRow active={tab.route === "schema"} icon="schema" label="Schema" meta={`${source?.columns ?? 0} fields`} depth={1} onClick={() => onNavigate("schema")} />
          <NavRow active={tab.route === "row-groups"} icon="columns" label="Row Groups" meta={`${source?.rowGroups ?? 0} paged`} depth={1} onClick={() => onNavigate("row-groups")} />
          <NavRow active={tab.route === "row-group-12"} icon="columns" label={`Row Group ${source?.sampleRowGroup ?? 0}`} meta={`${source?.sampleRows ?? 0} rows`} depth={2} onClick={() => onNavigate("row-group-12")} />
          <NavRow active={tab.route === "column-vendor"} icon="file" label={source?.sampleColumn ?? "Column"} meta="Column Chunk" depth={3} onClick={() => onNavigate("column-vendor")} />
        </>
      ) : (
        <QueryTree tab={tab} onNavigate={onNavigate} />
      )}
    </nav>
  );
}

function QueryTree({
  tab,
  onNavigate,
}: {
  tab: QueryTab;
  onNavigate: (route: QueryRoute) => void;
}) {
  const hasRun = tab.runStatus !== null;
  const completed = tab.runStatus === "completed";
  return (
    <>
      <NavRow active={tab.route === "query"} icon="query" label={tab.title} meta="Query root" depth={0} onClick={() => onNavigate("query")} />
      {hasRun ? (
        <>
          <NavRow active={tab.route === "run"} icon="run" label="Run" meta={tab.runStatus ?? ""} depth={1} onClick={() => onNavigate("run")} />
          <NavRow active={tab.route === "plans"} icon="plan" label="Plans" meta={completed ? "4 artifacts" : "1 captured"} depth={2} onClick={() => onNavigate("plans")} />
          <NavRow active={tab.route === "artifact-logical"} icon="plan" label="Initial Logical" meta="artifact" depth={3} onClick={() => onNavigate("artifact-logical")} />
          {completed ? (
            <>
              <NavRow active={tab.route === "artifact-optimized"} icon="plan" label="Optimized Logical" meta="artifact" depth={3} onClick={() => onNavigate("artifact-optimized")} />
              <NavRow active={tab.route === "artifact-physical"} icon="plan" label="Physical" meta="artifact" depth={3} onClick={() => onNavigate("artifact-physical")} />
              <NavRow active={tab.route === "artifact-executed"} icon="plan" label="Executed Physical" meta="artifact" depth={3} onClick={() => onNavigate("artifact-executed")} />
              <NavRow active={tab.route === "operator-scan"} icon="file" label="DataSourceExec · trips" meta="operator" depth={4} onClick={() => onNavigate("operator-scan")} />
              <NavRow active={tab.route === "results"} icon="table" label="Results" meta="18,423 rows" depth={2} onClick={() => onNavigate("results")} />
              <NavRow active={tab.route === "arrow-batches"} icon="batch" label="Arrow Batches" meta="218 total" depth={2} onClick={() => onNavigate("arrow-batches")} />
              <NavRow active={tab.route === "batch-17"} icon="batch" label="Batch 17" meta="1,024 rows" depth={3} onClick={() => onNavigate("batch-17")} />
            </>
          ) : null}
        </>
      ) : (
        <div className="sbp-nav-empty">No Run yet · SQL and bindings stay on the Query root.</div>
      )}
    </>
  );
}

function ColumnNavigator({ model }: { model: WorkspaceModel }) {
  const tab = model.focusedTab;
  if (!tab) return <EmptyNavigator />;
  const go = (route: InspectionRoute | QueryRoute) => model.onNavigate(tab.id, route);
  return (
    <div className="sbp-column-nav" aria-label={`${kindLabel(tab)} column hierarchy`}>
      {tab.kind === "inspection" ? (
        <>
          <nav aria-label="Target children">
            <ColumnTitle label={tab.title} />
            <ColumnButton active={tab.route === "overview"} label="Overview" detail="Target root" onClick={() => go("overview")} />
            <ColumnButton active={tab.route === "schema"} label="Schema" detail={`${sources[tab.sourceId].columns} fields`} onClick={() => go("schema")} />
            <ColumnButton active={tab.route.includes("row-") || tab.route === "column-vendor"} label="Row Groups" detail={`${sources[tab.sourceId].rowGroups} paged`} onClick={() => go("row-groups")} />
          </nav>
          <nav aria-label="Row Groups">
            <ColumnTitle label="Row Groups" />
            <ColumnButton active={tab.route === "row-group-12" || tab.route === "column-vendor"} label={`Row Group ${sources[tab.sourceId].sampleRowGroup}`} detail={`${sources[tab.sourceId].sampleRows} rows`} onClick={() => go("row-group-12")} />
            <ColumnButton label={sources[tab.sourceId].rowGroups > 1 ? "Other Row Groups" : "Only Row Group"} detail="collection page" onClick={() => go("row-groups")} />
            <ColumnButton label="Load next 100…" detail="cursor-bound" onClick={() => go("row-groups")} />
          </nav>
          <nav aria-label="Column Chunks">
            <ColumnTitle label={`Row Group ${sources[tab.sourceId].sampleRowGroup}`} />
            <ColumnButton active={tab.route === "column-vendor"} label={sources[tab.sourceId].sampleColumn} detail={sources[tab.sourceId].sampleCodec} onClick={() => go("column-vendor")} />
            <ColumnButton label="Other Column Chunks" detail={`${sources[tab.sourceId].columns - 1} columns`} onClick={() => go("row-group-12")} />
          </nav>
        </>
      ) : (
        <>
          <nav aria-label="Query hierarchy">
            <ColumnTitle label={tab.title} />
            <ColumnButton active={tab.route === "query"} label="Query" detail="SQL + bindings" onClick={() => go("query")} />
            {tab.runStatus ? <ColumnButton active={tab.route !== "query"} label="Run" detail={tab.runStatus} onClick={() => go("run")} /> : null}
          </nav>
          {tab.runStatus ? (
            <>
              <nav aria-label="Run evidence">
                <ColumnTitle label="Run" />
                <ColumnButton active={isPlanRoute(tab.route)} label="Plans" detail={tab.runStatus === "completed" ? "4 artifacts" : "1 captured"} onClick={() => go("plans")} />
                {tab.runStatus === "completed" ? <ColumnButton active={tab.route === "results"} label="Results" detail="leaf" onClick={() => go("results")} /> : null}
                {tab.runStatus === "completed" ? <ColumnButton active={tab.route === "arrow-batches" || tab.route === "batch-17"} label="Arrow Batches" detail="218 total" onClick={() => go("arrow-batches")} /> : null}
              </nav>
              <nav aria-label="Plan artifacts">
                <ColumnTitle label="Plans" />
                <ColumnButton active={tab.route === "artifact-logical"} label="Initial Logical" detail="artifact" onClick={() => go("artifact-logical")} />
                {tab.runStatus === "completed" ? <ColumnButton active={tab.route === "artifact-executed" || tab.route === "operator-scan"} label="Executed Physical" detail="artifact" onClick={() => go("artifact-executed")} /> : null}
                {tab.runStatus === "completed" ? <ColumnButton active={tab.route === "operator-scan"} label="DataSourceExec" detail="trips binding" onClick={() => go("operator-scan")} /> : null}
              </nav>
            </>
          ) : <div className="sbp-nav-empty">No Run yet · execute from the Query root.</div>}
        </>
      )}
    </div>
  );
}

function DeckNavigator({ model }: { model: WorkspaceModel }) {
  const tab = model.focusedTab;
  if (!tab) return <EmptyNavigator />;
  const go = (route: InspectionRoute | QueryRoute) => model.onNavigate(tab.id, route);
  return (
    <nav className="sbp-deck-nav" aria-label={`${kindLabel(tab)} evidence deck`}>
      <button type="button" className="sbp-deck-identity" onClick={() => go(tab.kind === "inspection" ? "overview" : "query")}>
        <span className={`sbp-tab-kind is-${tab.kind}`}>{tab.kind === "inspection" ? "I" : "Q"}</span>
        <span><strong>{tab.title}</strong><small>{tab.kind === "inspection" ? tab.shortRevision : "SQL + exact bindings"}</small></span>
      </button>
      {tab.kind === "inspection" ? (
        <>
          <DeckCard active={tab.route === "schema"} icon="schema" title="Schema" detail={`${sources[tab.sourceId].columns} logical fields`} onClick={() => go("schema")} />
          <DeckCard active={tab.route === "row-groups"} icon="columns" title="Row Groups" detail={`${sources[tab.sourceId].rowGroups} native groups · paged`} onClick={() => go("row-groups")} />
          <div className="sbp-deck-indent">
            <DeckCard active={tab.route === "row-group-12"} icon="columns" title={`Row Group ${sources[tab.sourceId].sampleRowGroup}`} detail={`${sources[tab.sourceId].sampleRows} rows`} onClick={() => go("row-group-12")} />
            <DeckCard active={tab.route === "column-vendor"} icon="file" title={sources[tab.sourceId].sampleColumn} detail={`Column Chunk · ${sources[tab.sourceId].sampleCodec}`} onClick={() => go("column-vendor")} />
          </div>
        </>
      ) : (
        <>
          <DeckCard active={tab.route === "query"} icon="query" title="Query" detail="SQL draft · 2 exact bindings" onClick={() => go("query")} />
          {tab.runStatus ? (
            <section className={`sbp-run-deck is-${tab.runStatus}`}>
              <button type="button" onClick={() => go("run")}>
                <span><Icon name="run" /></span>
                <span><strong>Run · {tab.runStatus}</strong><small>{tab.runId} · immutable inputs</small></span>
              </button>
              <div>
                <DeckMini active={isPlanRoute(tab.route)} label="Plans" value={tab.runStatus === "completed" ? "4" : "1"} onClick={() => go("plans")} />
                {tab.runStatus === "completed" ? <DeckMini active={tab.route === "results"} label="Results" value="18k" onClick={() => go("results")} /> : null}
                {tab.runStatus === "completed" ? <DeckMini active={tab.route === "arrow-batches" || tab.route === "batch-17"} label="Batches" value="218" onClick={() => go("arrow-batches")} /> : null}
              </div>
            </section>
          ) : <div className="sbp-nav-empty">No Run. Execute from the Query root.</div>}
          {tab.runStatus ? <DeckCard active={tab.route === "artifact-executed" || tab.route === "operator-scan"} icon="plan" title={tab.runStatus === "completed" ? "Executed Physical" : "Initial Logical"} detail="Plan Artifact" onClick={() => go(tab.runStatus === "completed" ? "artifact-executed" : "artifact-logical")} /> : null}
          {tab.runStatus === "completed" ? <div className="sbp-deck-indent"><DeckCard active={tab.route === "operator-scan"} icon="link" title="DataSourceExec · trips" detail="typed Scan Binding" onClick={() => go("operator-scan")} /></div> : null}
        </>
      )}
    </nav>
  );
}

function InspectionContent({
  tab,
  backlink,
  onNavigate,
  onReturn,
  onOpenLatest,
}: {
  tab: InspectionTab;
  backlink: RevealBacklink | null;
  onNavigate: (route: InspectionRoute) => void;
  onReturn: (queryTabId: string) => void;
  onOpenLatest: () => void;
}) {
  const source = sources[tab.sourceId];
  const heading = inspectionHeading(tab.route, source);
  return (
    <div className="sbp-page-surface">
      {backlink ? (
        <div className="sbp-reveal-banner">
          <span><Icon name="link" /> Revealed from typed Scan Binding · exact Run Revision</span>
          <button type="button" onClick={() => onReturn(backlink.queryTabId)}><Icon name="arrow" /> Back to Query / Operator</button>
        </div>
      ) : null}
      <header className="sbp-page-heading">
        <div>
          <span>INSPECTION · FIXED REVISION</span>
          <h1>{heading}</h1>
          <p title={source.path}>{tab.shortRevision} · {source.path}</p>
        </div>
        <button type="button" className="sbp-secondary-action" onClick={onOpenLatest}>
          <Icon name="refresh" /> Open Latest Revision
        </button>
      </header>
      <div className="sbp-page-body">
        {tab.route === "overview" ? <InspectionOverview source={source} revision={tab.revision} onNavigate={onNavigate} /> : null}
        {tab.route === "schema" ? <SchemaPage source={source} /> : null}
        {tab.route === "row-groups" ? <RowGroupsPage source={source} onNavigate={onNavigate} /> : null}
        {tab.route === "row-group-12" ? <RowGroupPage source={source} onNavigate={onNavigate} /> : null}
        {tab.route === "column-vendor" ? <ColumnChunkPage source={source} /> : null}
      </div>
    </div>
  );
}

function InspectionOverview({ source, revision, onNavigate }: { source: SourceFixture; revision: string; onNavigate: (route: InspectionRoute) => void }) {
  return (
    <div className="sbp-overview-grid">
      <section className="sbp-overview-primary">
        <span>PARQUET TARGET</span>
        <h2>{source.name}</h2>
        <p>{source.path}</p>
        <dl>
          <Fact label="Revision" value={revision} />
          <Fact label="Size" value={source.size} />
          <Fact label="Rows" value={source.rows} />
          <Fact label="Row Groups" value={String(source.rowGroups)} />
        </dl>
      </section>
      <button type="button" className="sbp-overview-link" onClick={() => onNavigate("schema")}>
        <Icon name="schema" /><span><strong>Schema</strong><small>{source.columns} logical fields</small></span><Icon name="chevron" />
      </button>
      <button type="button" className="sbp-overview-link" onClick={() => onNavigate("row-groups")}>
        <Icon name="columns" /><span><strong>Row Groups</strong><small>{source.rowGroups} native groups · paged</small></span><Icon name="chevron" />
      </button>
      <aside className="sbp-evidence-note">Opening this target did not execute <code>SELECT *</code>. Only inspection evidence is shown.</aside>
    </div>
  );
}

function SchemaPage({ source }: { source: SourceFixture }) {
  const rows = schemaRowsFor(source.id);
  return <EvidenceTable title={`${source.columns} logical fields`} columns={["Field", "Logical type", "Nullability"]} rows={rows} />;
}

function RowGroupsPage({ source, onNavigate }: { source: SourceFixture; onNavigate: (route: InspectionRoute) => void }) {
  const rowGroupNumbers = rowGroupWindow(source);
  return (
    <div className="sbp-collection-page">
      <CollectionHeader title="Row Groups" total={`${source.rowGroups} total`} coverage={`Showing 1–${Math.min(source.rowGroups, 100)} · cursor-bound page`} />
      <div className="sbp-row-list">
        {rowGroupNumbers.map((number) => (
          <button type="button" className={number === source.sampleRowGroup ? "is-emphasized" : ""} key={number} onClick={() => onNavigate("row-group-12")}>
            <span>RG {number}</span><strong>{number === source.sampleRowGroup ? source.sampleRows : rowsPerGroup(source)} rows</strong><small>{source.columns} Column Chunks · metadata fixture</small><Icon name="chevron" />
          </button>
        ))}
      </div>
    </div>
  );
}

function RowGroupPage({ source, onNavigate }: { source: SourceFixture; onNavigate: (route: InspectionRoute) => void }) {
  const columnRows = schemaRowsFor(source.id).slice(0, 4).map(([field], index) => [
    field,
    index === 0 ? source.sampleCodec : "ZSTD",
    index === 0 ? source.sampleCompressed : (["12.4 KiB", "18.8 KiB", "9.6 KiB"][index - 1] ?? "8.1 KiB"),
    source.sampleRows,
  ]);
  return (
    <div className="sbp-collection-page">
      <CollectionHeader title={`Row Group ${source.sampleRowGroup}`} total={`${source.sampleRows} rows`} coverage={`${source.columns} Column Chunks · bounded summaries`} />
      <EvidenceTable
        title="Column Chunks"
        columns={["Column", "Codec", "Compressed", "Values"]}
        rows={columnRows}
        onFirstRow={() => onNavigate("column-vendor")}
      />
    </div>
  );
}

function ColumnChunkPage({ source }: { source: SourceFixture }) {
  const [minimum, maximum] = sampleBoundsFor(source.id);
  return (
    <div className="sbp-detail-grid">
      <section className="sbp-detail-card is-primary">
        <span>COLUMN CHUNK</span><h2>{source.sampleColumn}</h2><p>Row Group {source.sampleRowGroup} · physical column 0</p>
        <dl><Fact label="Codec" value={source.sampleCodec} /><Fact label="Values" value={source.sampleRows} /><Fact label="Compressed" value={source.sampleCompressed} /><Fact label="Offset" value={source.sampleOffset} /></dl>
      </section>
      <section className="sbp-detail-card"><span>STATISTICS</span><h3>Observed bounds</h3><dl><Fact label="Min" value={minimum} /><Fact label="Max" value={maximum} /><Fact label="Nulls" value="0" /></dl></section>
      <section className="sbp-detail-card"><span>INDEX AVAILABILITY</span><h3>Evidence state</h3><dl><Fact label="Column Index" value="Not loaded" /><Fact label="Offset Index" value="Not loaded" /><Fact label="Bloom filter" value="Not present" /></dl></section>
    </div>
  );
}

function QueryContent({
  tab,
  planMode,
  onNavigate,
  onPlanMode,
  onReveal,
  onReplaceRun,
  onUpdateSqlDraft,
}: {
  tab: QueryTab;
  planMode: PlanMode;
  onNavigate: (route: QueryRoute) => void;
  onPlanMode: (mode: PlanMode) => void;
  onReveal: () => void;
  onReplaceRun: (status: Exclude<RunStatus, null>) => void;
  onUpdateSqlDraft: (sqlDraft: string) => void;
}) {
  return (
    <div className="sbp-page-surface">
      <header className="sbp-page-heading">
        <div><span>QUERY CONTEXT · INDEPENDENT</span><h1>{queryHeading(tab)}</h1><p>2 exact-revision Table Bindings · Run Input remains immutable</p></div>
        {tab.runStatus ? <span className={`sbp-run-status is-${tab.runStatus}`}>{tab.runStatus}</span> : <span className="sbp-run-status">no run</span>}
      </header>
      <div className="sbp-page-body">
        {tab.route === "query" ? (
          <QueryRoot
            sqlDraft={tab.sqlDraft}
            bindings={tab.draftBindings}
            onSqlDraftChange={onUpdateSqlDraft}
            onReplaceRun={onReplaceRun}
          />
        ) : null}
        {tab.route === "run" ? <RunPage tab={tab} onNavigate={onNavigate} /> : null}
        {tab.route === "plans" ? <PlansPage tab={tab} onNavigate={onNavigate} /> : null}
        {isArtifactRoute(tab.route) ? <PlanArtifactPage route={tab.route} mode={planMode} onMode={onPlanMode} onNavigate={onNavigate} /> : null}
        {tab.route === "operator-scan" && tab.runBindings ? <OperatorPage binding={tab.runBindings.trips} mode={planMode} onMode={onPlanMode} onReveal={onReveal} /> : null}
        {tab.route === "results" ? <ResultsPage /> : null}
        {tab.route === "arrow-batches" ? <ArrowBatchesPage onNavigate={onNavigate} /> : null}
        {tab.route === "batch-17" ? <BatchPage /> : null}
      </div>
    </div>
  );
}

function QueryRoot({
  sqlDraft,
  bindings,
  onSqlDraftChange,
  onReplaceRun,
}: {
  sqlDraft: string;
  bindings: QueryBindingsFixture;
  onSqlDraftChange: (sqlDraft: string) => void;
  onReplaceRun: (status: "completed" | "failed") => void;
}) {
  return (
    <div className="sbp-query-root">
      <section className="sbp-sql-editor">
        <header><span>SQL DRAFT</span><small>Editable Query Context state</small></header>
        <textarea
          aria-label="SQL draft"
          value={sqlDraft}
          onChange={(event) => onSqlDraftChange(event.currentTarget.value)}
          spellCheck={false}
        />
        <footer><button type="button" onClick={() => onReplaceRun("completed")}><Icon name="run" /> Run mock</button><button type="button" className="is-danger" onClick={() => onReplaceRun("failed")}>Simulate failed Run</button></footer>
      </section>
      <section className="sbp-binding-panel">
        <header><span>TABLE BINDINGS</span><small>Resolved before execution</small></header>
        <BindingRow relation="trips" source={sources.trips} revision={bindings.trips} />
        <BindingRow relation="zones" source={sources.zones} revision={bindings.zones} />
        <p>Source changes require explicit Rebind. Running never chooses latest bytes implicitly.</p>
      </section>
    </div>
  );
}

function RunPage({ tab, onNavigate }: { tab: QueryTab; onNavigate: (route: QueryRoute) => void }) {
  if (tab.runStatus === "failed") {
    return (
      <div className="sbp-run-page is-failed">
        <section><span>FAILED RUN</span><h2>{tab.runId}</h2><p>DataFusion planning rejected an unresolved relation after this attempt was accepted. The previous successful Run was not restored.</p></section>
        <button type="button" onClick={() => onNavigate("plans")}><Icon name="plan" /><span><strong>Plans</strong><small>Initial Logical artifact captured before failure</small></span><Icon name="chevron" /></button>
      </div>
    );
  }
  return (
    <div className="sbp-run-page">
      <section className="sbp-run-summary">
        <span>CURRENT RUN · COMPLETED</span><h2>{tab.runId}</h2><p>This page is the Run root; there is no redundant Summary breadcrumb level.</p>
        <div><Metric label="Duration" value="1.84 s" /><Metric label="Rows" value="18,423" /><Metric label="Batches" value="218" /><Metric label="Bindings" value="2" /></div>
      </section>
      <div className="sbp-run-children">
        <EvidenceLink icon="plan" title="Plans" detail="4 native artifacts" onClick={() => onNavigate("plans")} />
        <EvidenceLink icon="table" title="Results" detail="18,423 rows · preview 500" onClick={() => onNavigate("results")} />
        <EvidenceLink icon="batch" title="Arrow Batches" detail="218 total · 64 captured" onClick={() => onNavigate("arrow-batches")} />
      </div>
    </div>
  );
}

function PlansPage({ tab, onNavigate }: { tab: QueryTab; onNavigate: (route: QueryRoute) => void }) {
  const artifacts: Array<[string, string, QueryRoute]> = tab.runStatus === "failed"
    ? [["Initial Logical", "Captured before planning failed", "artifact-logical"]]
    : [
      ["Initial Logical", "8 operators · complete", "artifact-logical"],
      ["Optimized Logical", "6 operators · complete", "artifact-optimized"],
      ["Physical", "7 operators · complete", "artifact-physical"],
      ["Executed Physical", "7 operators · terminal metrics", "artifact-executed"],
    ];
  return (
    <div className="sbp-plans-page">
      <CollectionHeader title="Plan Artifacts" total={`${artifacts.length} captured`} coverage="Engine-native phases · Raw remains authoritative" />
      <div className="sbp-artifact-list">
        {artifacts.map(([name, detail, route], index) => (
          <button type="button" key={name} onClick={() => onNavigate(route)}><span>{index + 1}</span><Icon name="plan" /><span><strong>{name}</strong><small>{detail}</small></span><Icon name="chevron" /></button>
        ))}
      </div>
    </div>
  );
}

function PlanArtifactPage({ route, mode, onMode, onNavigate }: { route: QueryRoute; mode: PlanMode; onMode: (mode: PlanMode) => void; onNavigate: (route: QueryRoute) => void }) {
  const name = artifactName(route);
  const physical = route === "artifact-physical" || route === "artifact-executed";
  const interactive = route === "artifact-executed";
  return (
    <div className="sbp-plan-page">
      <PlanToolbar title={name} mode={mode} onMode={onMode} />
      {mode === "raw" ? <RawPlan /> : mode === "profile" ? <ProfilePlan /> : <PlanMap physical={physical} onSelectScan={interactive ? () => onNavigate("operator-scan") : undefined} />}
    </div>
  );
}

function OperatorPage({ binding, mode, onMode, onReveal }: { binding: RevisionFixture; mode: PlanMode; onMode: (mode: PlanMode) => void; onReveal: () => void }) {
  return (
    <div className="sbp-plan-page">
      <PlanToolbar title="Executed Physical" mode={mode} onMode={onMode} />
      <div className="sbp-plan-layout">
        <PlanMap onSelectScan={() => undefined} selected />
        <aside className="sbp-operator-inspector">
          <span>SELECTED OPERATOR</span><h2>DataSourceExec · trips</h2><p>Typed operator projection. Raw text was not parsed to create this relationship.</p>
          <dl><Fact label="Relation" value="trips" /><Fact label="Target" value={sources.trips.name} /><Fact label="Revision" value={binding.shortRevision} /><Fact label="Range" value="Target level only" /></dl>
          <button type="button" onClick={onReveal}><Icon name="link" /> Reveal exact Revision</button>
        </aside>
      </div>
    </div>
  );
}

function PlanToolbar({ title, mode, onMode }: { title: string; mode: PlanMode; onMode: (mode: PlanMode) => void }) {
  return (
    <header className="sbp-plan-toolbar"><div><span>PLAN ARTIFACT</span><strong>{title}</strong></div><div role="group" aria-label="Plan display mode">{(["map", "profile", "raw"] as PlanMode[]).map((item) => <button type="button" className={mode === item ? "is-active" : ""} key={item} onClick={() => onMode(item)} aria-pressed={mode === item}>{capitalize(item)}</button>)}</div></header>
  );
}

function PlanMap({ onSelectScan, selected = false, physical = true }: { onSelectScan?: () => void; selected?: boolean; physical?: boolean }) {
  return (
    <div className="sbp-plan-map">
      <div className="sbp-plan-node"><span>OUTPUT</span><strong>ProjectionExec</strong><small>zone, revenue</small></div><i />
      <div className="sbp-plan-node is-join"><span>JOIN</span><strong>HashJoinExec</strong><small>location_id</small></div><i />
      <div className="sbp-plan-branches"><button type="button" className={selected ? "is-selected" : ""} onClick={onSelectScan} disabled={!onSelectScan}><span>SCAN</span><strong>{physical ? "DataSourceExec" : "TableScan"} · trips</strong><small>18.4M rows · typed binding</small></button><button type="button" disabled><span>SCAN</span><strong>{physical ? "DataSourceExec" : "TableScan"} · zones</strong><small>265 rows · typed binding</small></button></div>
    </div>
  );
}

function ProfilePlan() {
  return <div className="sbp-profile-list"><MetricBar label="HashJoinExec" value="1.21 s" width="86%" /><MetricBar label="DataSourceExec · trips" value="824 ms" width="61%" /><MetricBar label="ProjectionExec" value="188 ms" width="24%" /><p>Bars compare only captured duration observations from this Artifact.</p></div>;
}

function RawPlan() {
  return <pre className="sbp-raw-plan">{`ProjectionExec: expr=[zone@0, revenue@1]\n  HashJoinExec: mode=CollectLeft, join_type=Inner\n    DataSourceExec: relation=trips projection=[...]\n    DataSourceExec: relation=zones projection=[...]\n\n-- Authoritative native capture · complete --`}</pre>;
}

function ResultsPage() {
  return (
    <div className="sbp-results-page">
      <CollectionHeader title="Results" total="18,423 total rows" coverage="Preview retains first 500 · 2 output columns" />
      <EvidenceTable columns={["zone", "revenue"]} rows={[["Midtown Center", "$918,302.17"], ["Upper East Side", "$721,884.09"], ["JFK Airport", "$694,201.63"], ["Times Sq / Theatre District", "$621,990.10"], ["LaGuardia Airport", "$590,242.76"]]} />
      <footer>Rows and preview pages are display state, not breadcrumb nodes.</footer>
    </div>
  );
}

function ArrowBatchesPage({ onNavigate }: { onNavigate: (route: QueryRoute) => void }) {
  return (
    <div className="sbp-collection-page">
      <CollectionHeader title="Arrow Batches" total="218 total" coverage="64 Batch Summaries captured · not 64 total" />
      <div className="sbp-batch-list">{[15, 16, 17, 18, 19, 20].map((number) => <button type="button" className={number === 17 ? "is-emphasized" : ""} key={number} onClick={() => onNavigate("batch-17")}><Icon name="batch" /><span><strong>Batch {number}</strong><small>1,024 rows · 2 columns</small></span><span>{number === 20 ? "72.4 KiB" : "74.1 KiB"}</span><Icon name="chevron" /></button>)}</div>
    </div>
  );
}

function BatchPage() {
  return <div className="sbp-detail-grid"><section className="sbp-detail-card is-primary"><span>ARROW BATCH · RUN-SCOPED</span><h2>Batch 17</h2><p>Final output batch summary</p><dl><Fact label="Rows" value="1,024" /><Fact label="Columns" value="2" /><Fact label="Approx. bytes" value="74.1 KiB" /></dl></section><section className="sbp-detail-card"><span>OUTPUT SCHEMA</span><h3>Captured fields</h3><dl><Fact label="zone" value="Utf8" /><Fact label="revenue" value="Decimal128" /></dl></section><aside className="sbp-evidence-note">Batch 17 has identity only inside run-007. It is not a source Row Group or result page.</aside></div>;
}

function EvidenceTable({ title, columns, rows, onFirstRow }: { title?: string; columns: string[]; rows: string[][]; onFirstRow?: () => void }) {
  return (
    <section className="sbp-evidence-table-wrap">{title ? <header><strong>{title}</strong><small>{rows.length} preview rows</small></header> : null}<div><table><thead><tr>{columns.map((column) => <th key={column}>{column}</th>)}</tr></thead><tbody>{rows.map((row, rowIndex) => {
      const interactive = rowIndex === 0 && Boolean(onFirstRow);
      return <tr key={`${row[0]}-${rowIndex}`} className={interactive ? "is-clickable" : ""} onClick={interactive ? onFirstRow : undefined} tabIndex={interactive ? 0 : undefined} onKeyDown={interactive ? (event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          onFirstRow?.();
        }
      } : undefined} aria-label={interactive ? `Open ${row[0]} details` : undefined}>{row.map((cell, cellIndex) => <td key={`${cell}-${cellIndex}`}>{cell}</td>)}</tr>;
    })}</tbody></table></div></section>
  );
}

function BindingRow({ relation, source, revision }: { relation: string; source: SourceFixture; revision: RevisionFixture }) {
  return <div className="sbp-binding-row"><code>{relation}</code><span><strong>{source.name}</strong><small>{revision.shortRevision} · exact</small></span><button type="button" disabled title="Not implemented in this throwaway prototype">Rebind…</button></div>;
}

function CollectionHeader({ title, total, coverage }: { title: string; total: string; coverage: string }) {
  return <header className="sbp-collection-header"><div><span>STRUCTURAL COLLECTION</span><h2>{title}</h2></div><div><strong>{total}</strong><small>{coverage}</small></div></header>;
}

function EvidenceLink({ icon, title, detail, onClick }: { icon: IconName; title: string; detail: string; onClick: () => void }) {
  return <button type="button" onClick={onClick}><Icon name={icon} /><span><strong>{title}</strong><small>{detail}</small></span><Icon name="chevron" /></button>;
}

function Metric({ label, value }: { label: string; value: string }) {
  return <span><small>{label}</small><strong>{value}</strong></span>;
}

function MetricBar({ label, value, width }: { label: string; value: string; width: string }) {
  return <div><span><strong>{label}</strong><small>{value}</small></span><i><b style={{ width }} /></i></div>;
}

function Fact({ label, value }: { label: string; value: string }) {
  return <><dt>{label}</dt><dd>{value}</dd></>;
}

function NavRow({ active, icon, label, meta, depth, onClick }: { active: boolean; icon: IconName; label: string; meta: string; depth: number; onClick: () => void }) {
  return <button type="button" className={active ? "is-active" : ""} style={{ "--nav-depth": depth } as React.CSSProperties} onClick={onClick} aria-current={active ? "location" : undefined}><Icon name={icon} /><span><strong>{label}</strong><small>{meta}</small></span></button>;
}

function ColumnTitle({ label }: { label: string }) {
  return <header><strong>{label}</strong><small>Choose a child</small></header>;
}

function ColumnButton({ active = false, label, detail, onClick }: { active?: boolean; label: string; detail: string; onClick: () => void }) {
  return <button type="button" className={active ? "is-active" : ""} onClick={onClick} aria-current={active ? "location" : undefined}><span><strong>{label}</strong><small>{detail}</small></span><Icon name="chevron" /></button>;
}

function DeckCard({ active, icon, title, detail, onClick }: { active: boolean; icon: IconName; title: string; detail: string; onClick: () => void }) {
  return <button type="button" className={`sbp-deck-card${active ? " is-active" : ""}`} onClick={onClick} aria-current={active ? "location" : undefined}><span><Icon name={icon} /></span><span><strong>{title}</strong><small>{detail}</small></span><Icon name="chevron" /></button>;
}

function DeckMini({ active, label, value, onClick }: { active: boolean; label: string; value: string; onClick: () => void }) {
  return <button type="button" className={active ? "is-active" : ""} onClick={onClick} aria-current={active ? "location" : undefined}><strong>{value}</strong><small>{label}</small></button>;
}

function EmptyNavigator() {
  return <div className="sbp-nav-empty">Focus a Pane and select a Tab to project its hierarchy here.</div>;
}

function PrototypeSwitcher({ variant, onMove }: { variant: VariantKey; onMove: (offset: number) => void }) {
  const metadata = variants.find((item) => item.key === variant) ?? variants[0];
  return <div className="sbp-switcher" role="toolbar" aria-label="Prototype variants"><button type="button" onClick={() => onMove(-1)} aria-label="Previous variant">←</button><div><strong>{metadata.key} — {metadata.name}</strong><span>{metadata.stance} · use ← →</span></div><button type="button" onClick={() => onMove(1)} aria-label="Next variant">→</button></div>;
}

function breadcrumbItems(tab: WorkTab): Array<{ label: string; route: InspectionRoute | QueryRoute }> {
  if (tab.kind === "inspection") {
    const source = sources[tab.sourceId];
    const items: Array<{ label: string; route: InspectionRoute }> = [{ label: tab.title, route: "overview" }];
    if (tab.route === "schema") items.push({ label: "Schema", route: "schema" });
    if (["row-groups", "row-group-12", "column-vendor"].includes(tab.route)) items.push({ label: "Row Groups", route: "row-groups" });
    if (["row-group-12", "column-vendor"].includes(tab.route)) items.push({ label: `Row Group ${source.sampleRowGroup}`, route: "row-group-12" });
    if (tab.route === "column-vendor") items.push({ label: source.sampleColumn, route: "column-vendor" });
    return items;
  }
  const items: Array<{ label: string; route: QueryRoute }> = [{ label: tab.title, route: "query" }];
  if (tab.route === "query") return items;
  items.push({ label: "Run", route: "run" });
  if (isPlanRoute(tab.route)) items.push({ label: "Plans", route: "plans" });
  if (isArtifactRoute(tab.route) || tab.route === "operator-scan") items.push({ label: artifactName(tab.route === "operator-scan" ? "artifact-executed" : tab.route), route: tab.route === "operator-scan" ? "artifact-executed" : tab.route });
  if (tab.route === "operator-scan") items.push({ label: "DataSourceExec · trips", route: "operator-scan" });
  if (tab.route === "results") items.push({ label: "Results", route: "results" });
  if (tab.route === "arrow-batches" || tab.route === "batch-17") items.push({ label: "Arrow Batches", route: "arrow-batches" });
  if (tab.route === "batch-17") items.push({ label: "Batch 17", route: "batch-17" });
  return items;
}

function onTabKeyDown(event: ReactKeyboardEvent<HTMLButtonElement>, paneId: PaneId, tabIds: string[], index: number, onSelect: (paneId: PaneId, tabId: string) => void) {
  let next = index;
  if (event.key === "ArrowLeft") next = (index - 1 + tabIds.length) % tabIds.length;
  else if (event.key === "ArrowRight") next = (index + 1) % tabIds.length;
  else if (event.key === "Home") next = 0;
  else if (event.key === "End") next = tabIds.length - 1;
  else return;
  event.preventDefault();
  event.stopPropagation();
  onSelect(paneId, tabIds[next]);
  const list = event.currentTarget.closest('[role="tablist"]');
  const buttons = list?.querySelectorAll<HTMLButtonElement>('[role="tab"]');
  window.requestAnimationFrame(() => buttons?.[next]?.focus());
}

function isArtifactRoute(route: QueryRoute): route is "artifact-logical" | "artifact-optimized" | "artifact-physical" | "artifact-executed" {
  return route.startsWith("artifact-");
}

function isPlanRoute(route: QueryRoute) {
  return route === "plans" || isArtifactRoute(route) || route === "operator-scan";
}

function canNavigateQuery(tab: QueryTab, route: QueryRoute) {
  if (!queryRoutes.includes(route)) return false;
  if (route === "query") return true;
  if (tab.runStatus === null) return false;
  if (tab.runStatus === "failed") {
    return route === "run" || route === "plans" || route === "artifact-logical";
  }
  return true;
}

function schemaRowsFor(sourceId: SourceId): string[][] {
  if (sourceId === "zones") {
    return [
      ["LocationID", "INT32", "required"],
      ["Borough", "UTF8", "optional"],
      ["Zone", "UTF8", "required"],
      ["service_zone", "UTF8", "optional"],
    ];
  }
  if (sourceId === "orders") {
    return [
      ["order_id", "UTF8", "required"],
      ["customer_id", "UTF8", "required"],
      ["ordered_at", "TIMESTAMP[us]", "required"],
      ["status", "UTF8", "required"],
      ["total", "DECIMAL(12,2)", "optional"],
      ["items", "LIST<STRUCT>", "optional"],
    ];
  }
  return [
    ["vendor_id", "INT32", "required"],
    ["pickup_at", "TIMESTAMP[us]", "required"],
    ["dropoff_at", "TIMESTAMP[us]", "optional"],
    ["location.pickup_id", "INT32", "optional"],
    ["location.dropoff_id", "INT32", "optional"],
    ["total_amount", "DECIMAL(12,2)", "optional"],
  ];
}

function rowGroupWindow(source: SourceFixture): number[] {
  const count = Math.min(6, source.rowGroups);
  const start = Math.max(0, Math.min(source.sampleRowGroup - 1, source.rowGroups - count));
  return Array.from({ length: count }, (_, index) => start + index);
}

function rowsPerGroup(source: SourceFixture): string {
  const totalRows = Number(source.rows.replaceAll(",", ""));
  return Math.round(totalRows / source.rowGroups).toLocaleString("en-US");
}

function sampleBoundsFor(sourceId: SourceId): [string, string] {
  if (sourceId === "zones") return ["1", "265"];
  if (sourceId === "orders") return ["ORD-000001", "ORD-100407"];
  return ["1", "6"];
}

function artifactName(route: QueryRoute) {
  if (route === "artifact-logical") return "Initial Logical";
  if (route === "artifact-optimized") return "Optimized Logical";
  if (route === "artifact-physical") return "Physical";
  return "Executed Physical";
}

function inspectionHeading(route: InspectionRoute, source?: SourceFixture) {
  if (route === "overview") return "Target Overview";
  if (route === "schema") return "Schema";
  if (route === "row-groups") return "Row Groups";
  if (route === "row-group-12") return `Row Group ${source?.sampleRowGroup ?? 0}`;
  return source?.sampleColumn ?? "Column Chunk";
}

function queryHeading(tab: QueryTab) {
  if (tab.route === "query") return "Query";
  if (tab.route === "run") return tab.runStatus === "failed" ? "Run failed" : "Run";
  if (tab.route === "plans") return "Plans";
  if (isArtifactRoute(tab.route)) return artifactName(tab.route);
  if (tab.route === "operator-scan") return "DataSourceExec · trips";
  if (tab.route === "results") return "Results";
  if (tab.route === "arrow-batches") return "Arrow Batches";
  return "Batch 17";
}

function routeLabel(tab: WorkTab) {
  return tab.kind === "inspection" ? inspectionHeading(tab.route, sources[tab.sourceId]) : queryHeading(tab);
}

function kindLabel(tab: WorkTab) {
  return tab.kind === "inspection" ? "Inspection Tab" : "Query Tab";
}

function runTabLabel(tab: QueryTab) {
  return tab.runStatus ? `Run · ${tab.runStatus}` : "No Run";
}

function findPaneForTab(panes: PaneState, tabId: string): PaneId | null {
  if (panes.left.includes(tabId)) return "left";
  if (panes.right.includes(tabId)) return "right";
  return null;
}

function otherPane(paneId: PaneId): PaneId {
  return paneId === "left" ? "right" : "left";
}

function isSourceId(value: string): value is SourceId {
  return value === "green" || value === "orders" || value === "trips" || value === "zones";
}

function capitalize(value: string) {
  return `${value.charAt(0).toUpperCase()}${value.slice(1)}`;
}

function variantName(variant: VariantKey) {
  return variants.find((item) => item.key === variant)?.name ?? variants[0].name;
}

function readVariant(): VariantKey {
  const value = new URL(window.location.href).searchParams.get("variant")?.toUpperCase();
  return value === "B" || value === "C" ? value : "A";
}

function writeVariant(variant: VariantKey) {
  const url = new URL(window.location.href);
  url.searchParams.set("variant", variant);
  window.history.pushState({ prototypeVariant: variant }, "", url);
}

function isEditableTarget(target: EventTarget | null) {
  if (!(target instanceof HTMLElement)) return false;
  return target.matches("button, input, textarea, select, [role='tab'], [contenteditable], [contenteditable='true']")
    || Boolean(target.closest("button, input, textarea, select, [role='tab'], [contenteditable], [contenteditable='true']"));
}

function Icon({ name }: { name: IconName }) {
  const common = { width: 16, height: 16, viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", strokeWidth: 1.7, strokeLinecap: "round" as const, strokeLinejoin: "round" as const, "aria-hidden": true };
  if (name === "file") return <svg {...common}><path d="M6 2.8h7l5 5V21H6z" /><path d="M13 2.8V8h5" /></svg>;
  if (name === "folder") return <svg {...common}><path d="M3 6.5h7l2 2h9v10.5H3z" /><path d="M3 9h18" /></svg>;
  if (name === "plus") return <svg {...common}><path d="M12 5v14M5 12h14" /></svg>;
  if (name === "query") return <svg {...common}><path d="M4 4h16v13H4z" /><path d="m7 8 3 2-3 2M12 13h5" /><path d="M8 21h8" /></svg>;
  if (name === "plan") return <svg {...common}><circle cx="12" cy="5" r="2" /><circle cx="6" cy="18" r="2" /><circle cx="18" cy="18" r="2" /><path d="M12 7v4M6 16v-3h12v3" /></svg>;
  if (name === "link") return <svg {...common}><path d="m10 13 4-4" /><path d="M8 16H6a4 4 0 0 1 0-8h3M16 8h2a4 4 0 0 1 0 8h-3" /></svg>;
  if (name === "columns") return <svg {...common}><rect x="3" y="4" width="18" height="16" rx="2" /><path d="M10 4v16" /></svg>;
  if (name === "schema") return <svg {...common}><path d="M5 4h14v5H5zM5 15h6v5H5zM15 15h4v5h-4zM12 9v3M8 12h9M8 12v3M17 12v3" /></svg>;
  if (name === "table") return <svg {...common}><path d="M3 5h18v14H3zM3 10h18M9 5v14" /></svg>;
  if (name === "batch") return <svg {...common}><path d="m12 3 9 5-9 5-9-5z" /><path d="m3 12 9 5 9-5M3 16l9 5 9-5" /></svg>;
  if (name === "run") return <svg {...common}><circle cx="12" cy="12" r="9" /><path d="m10 8 6 4-6 4z" /></svg>;
  if (name === "refresh") return <svg {...common}><path d="M20 7v5h-5" /><path d="M4 17v-5h5" /><path d="M6.1 8a7 7 0 0 1 11.5-1L20 9M4 15l2.4 2a7 7 0 0 0 11.5-1" /></svg>;
  if (name === "close") return <svg {...common}><path d="m7 7 10 10M17 7 7 17" /></svg>;
  if (name === "arrow") return <svg {...common}><path d="M5 12h14M14 7l5 5-5 5" /></svg>;
  return <svg {...common}><path d="m9 6 6 6-6 6" /></svg>;
}
