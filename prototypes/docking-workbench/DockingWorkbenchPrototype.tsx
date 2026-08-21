/// <reference types="vite/client" />
// Three Docking Workbench variants on one Code-OSS 1.132 Modern UI baseline,
// switchable through ?variant=A|B|C.
// PROTOTYPE — in-memory Browser Mock only; no native reads or shell execution.
import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type DragEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";
import {
  PrototypeSwitcher,
  type PrototypeVariant,
} from "../PrototypeSwitcher";

type VariantKey = "A" | "B" | "C";
type DockRegionId = "primary" | "secondary" | "panel";
type WorkbenchViewId = "explorer" | "outline" | "evidence";

interface DockState {
  regions: Record<DockRegionId, WorkbenchViewId[]>;
  visible: Record<DockRegionId, boolean>;
  active: Record<DockRegionId, WorkbenchViewId | null>;
  primaryWidth: number;
  secondaryWidth: number;
  panelHeight: number;
}

const VARIANTS: readonly PrototypeVariant<VariantKey>[] = [
  {
    key: "A",
    name: "Modern UI Parts",
    stance: "Floating Primary + Editor + Secondary + Bottom Panel",
  },
  {
    key: "B",
    name: "Stacked Tool Deck",
    stance: "Explorer and Outline share one compact side stack",
  },
  {
    key: "C",
    name: "Tabbed Edge Docks",
    stance: "Each Tool area shows one active View at a time",
  },
];

const VIEW_META: Record<WorkbenchViewId, {
  title: string;
  icon: string;
  hint: string;
}> = {
  explorer: {
    title: "Explorer",
    icon: "files",
    hint: "Workspace discovery only",
  },
  outline: {
    title: "Outline",
    icon: "list-tree",
    hint: "Follows the active File or Run Tab",
  },
  evidence: {
    title: "Evidence",
    icon: "output",
    hint: "A Panel host, not a shell Terminal",
  },
};

const REGION_META: Record<DockRegionId, { label: string; short: string }> = {
  primary: { label: "Primary Side Bar", short: "Left" },
  secondary: { label: "Secondary Side Bar", short: "Right" },
  panel: { label: "Bottom Panel", short: "Bottom" },
};

export function DockingWorkbenchPrototype() {
  const [variant, setVariant] = useState(readVariant);
  const [dock, setDock] = useState(() => initialDockState(variant));
  const [draggedView, setDraggedView] = useState<WorkbenchViewId | null>(null);
  const [dropRegion, setDropRegion] = useState<DockRegionId | null>(null);

  const selectVariant = useCallback((next: VariantKey) => {
    const url = new URL(window.location.href);
    url.searchParams.set("variant", next);
    window.history.replaceState(null, "", url);
    setVariant(next);
    setDock(initialDockState(next));
    setDraggedView(null);
    setDropRegion(null);
  }, []);

  const cycleVariant = useCallback((offset: number) => {
    const index = VARIANTS.findIndex((candidate) => candidate.key === variant);
    const next = VARIANTS[(index + offset + VARIANTS.length) % VARIANTS.length];
    selectVariant(next.key);
  }, [selectVariant, variant]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      const target = event.target as HTMLElement | null;
      if (target?.closest("button, input, textarea, [contenteditable='true'], [role='separator']")) return;
      event.preventDefault();
      cycleVariant(event.key === "ArrowRight" ? 1 : -1);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [cycleVariant]);

  const moveView = useCallback((viewId: WorkbenchViewId, region: DockRegionId) => {
    setDock((current) => moveDockView(current, viewId, region));
    setDraggedView(null);
    setDropRegion(null);
  }, []);

  const toggleRegion = useCallback((region: DockRegionId) => {
    setDock((current) => ({
      ...current,
      visible: {
        ...current.visible,
        [region]: !current.visible[region],
      },
    }));
  }, []);

  const activateView = useCallback((region: DockRegionId, viewId: WorkbenchViewId) => {
    setDock((current) => ({
      ...current,
      active: { ...current.active, [region]: viewId },
      visible: { ...current.visible, [region]: true },
    }));
  }, []);

  const currentVariant = VARIANTS.find((candidate) => candidate.key === variant)
    ?? VARIANTS[0];
  const stateSummary = useMemo(() => (
    (Object.keys(VIEW_META) as WorkbenchViewId[]).map((viewId) => {
      const region = findViewRegion(dock, viewId);
      return `${VIEW_META[viewId].title} → ${region ? REGION_META[region].short : "—"}`;
    }).join(" · ")
  ), [dock]);

  return (
    <div
      className={`dwp-prototype is-variant-${variant.toLowerCase()} ${draggedView ? "is-dragging-view" : ""}`}
      style={{
        "--dwp-primary-width": `${dock.visible.primary ? dock.primaryWidth : 0}px`,
        "--dwp-secondary-width": `${dock.visible.secondary ? dock.secondaryWidth : 0}px`,
        "--dwp-panel-height": `${dock.visible.panel ? dock.panelHeight : 0}px`,
        "--dwp-primary-gap": dock.visible.primary ? "6px" : "0px",
        "--dwp-secondary-gap": dock.visible.secondary ? "6px" : "0px",
        "--dwp-panel-gap": dock.visible.panel ? "6px" : "0px",
      } as React.CSSProperties}
    >
      <PrototypeTitleBar dock={dock} onToggleRegion={toggleRegion} />
      <div className="dwp-workbench">
        <ActivityRail dock={dock} onRevealView={(viewId) => {
          const region = findViewRegion(dock, viewId);
          if (region) activateView(region, viewId);
        }} />
        <DockRegion
          region="primary"
          dock={dock}
          variant={variant}
          draggedView={draggedView}
          dropRegion={dropRegion}
          onActivate={activateView}
          onMoveView={moveView}
          onDragStart={setDraggedView}
          onDragEnd={() => {
            setDraggedView(null);
            setDropRegion(null);
          }}
          onDropIntent={setDropRegion}
        />
        {dock.visible.primary && (
          <DockResizeHandle
            region="primary"
            value={dock.primaryWidth}
            onChange={(value) => setDock((current) => ({
              ...current,
              primaryWidth: clamp(value, 180, 420),
            }))}
          />
        )}
        <div className="dwp-center-stack">
          <EditorSurface />
          {dock.visible.panel && (
            <DockResizeHandle
              region="panel"
              value={dock.panelHeight}
              onChange={(value) => setDock((current) => ({
                ...current,
                panelHeight: clamp(value, 120, 410),
              }))}
            />
          )}
          <DockRegion
            region="panel"
            dock={dock}
            variant={variant}
            draggedView={draggedView}
            dropRegion={dropRegion}
            onActivate={activateView}
            onMoveView={moveView}
            onDragStart={setDraggedView}
            onDragEnd={() => {
              setDraggedView(null);
              setDropRegion(null);
            }}
            onDropIntent={setDropRegion}
          />
        </div>
        {dock.visible.secondary && (
          <DockResizeHandle
            region="secondary"
            value={dock.secondaryWidth}
            onChange={(value) => setDock((current) => ({
              ...current,
              secondaryWidth: clamp(value, 200, 420),
            }))}
          />
        )}
        <DockRegion
          region="secondary"
          dock={dock}
          variant={variant}
          draggedView={draggedView}
          dropRegion={dropRegion}
          onActivate={activateView}
          onMoveView={moveView}
          onDragStart={setDraggedView}
          onDragEnd={() => {
            setDraggedView(null);
            setDropRegion(null);
          }}
          onDropIntent={setDropRegion}
        />
      </div>
      <div className="dwp-statusbar">
        <span><i className="codicon codicon-git-branch" /> feat/docking-workbench</span>
        <span className="dwp-state-readout">{stateSummary}</span>
        <span>Browser Mock · presentation only</span>
      </div>
      {import.meta.env.DEV && (
        <PrototypeSwitcher
          current={currentVariant}
          onPrevious={() => cycleVariant(-1)}
          onNext={() => cycleVariant(1)}
          className="dwp-switcher"
        />
      )}
    </div>
  );
}

function PrototypeTitleBar({
  dock,
  onToggleRegion,
}: {
  dock: DockState;
  onToggleRegion(region: DockRegionId): void;
}) {
  return (
    <header className="dwp-titlebar">
      <div className="dwp-title-left">
        <div className="dwp-traffic" aria-hidden="true"><i /><i /><i /></div>
        <div className="dwp-history" aria-hidden="true"><span>‹</span><span>›</span></div>
      </div>
      <button className="dwp-command-center" type="button">
        <i className="codicon codicon-search" aria-hidden="true" />
        prisena-demo.parquet — Overview
      </button>
      <div className="dwp-layout-controls" aria-label="Workbench regions">
        {(Object.keys(REGION_META) as DockRegionId[]).map((region) => (
          <button
            key={region}
            type="button"
            className={dock.visible[region] ? "is-active" : ""}
            aria-pressed={dock.visible[region]}
            aria-label={`Toggle ${REGION_META[region].label}`}
            title={`Toggle ${REGION_META[region].label}`}
            onClick={() => onToggleRegion(region)}
          >
            <i className={`codicon codicon-${region === "panel" ? "layout-panel" : region === "primary" ? "layout-sidebar-left" : "layout-sidebar-right"}`} />
          </button>
        ))}
      </div>
    </header>
  );
}

function ActivityRail({
  dock,
  onRevealView,
}: {
  dock: DockState;
  onRevealView(viewId: WorkbenchViewId): void;
}) {
  return (
    <nav className="dwp-activity" aria-label="Activity Bar">
      <div>
        {(Object.keys(VIEW_META) as WorkbenchViewId[]).map((viewId) => {
          const region = findViewRegion(dock, viewId);
          const active = region ? dock.active[region] === viewId && dock.visible[region] : false;
          return (
            <button
              key={viewId}
              type="button"
              className={active ? "is-active" : ""}
              aria-label={`Reveal ${VIEW_META[viewId].title}`}
              title={`Reveal ${VIEW_META[viewId].title}`}
              onClick={() => onRevealView(viewId)}
            >
              <i className={`codicon codicon-${VIEW_META[viewId].icon}`} />
            </button>
          );
        })}
      </div>
      <div><i className="codicon codicon-account" /><i className="codicon codicon-gear" /></div>
    </nav>
  );
}

interface DockRegionProps {
  region: DockRegionId;
  dock: DockState;
  variant: VariantKey;
  draggedView: WorkbenchViewId | null;
  dropRegion: DockRegionId | null;
  onActivate(region: DockRegionId, viewId: WorkbenchViewId): void;
  onMoveView(viewId: WorkbenchViewId, region: DockRegionId): void;
  onDragStart(viewId: WorkbenchViewId): void;
  onDragEnd(): void;
  onDropIntent(region: DockRegionId | null): void;
}

function DockRegion({
  region,
  dock,
  variant,
  draggedView,
  dropRegion,
  onActivate,
  onMoveView,
  onDragStart,
  onDragEnd,
  onDropIntent,
}: DockRegionProps) {
  const views = dock.regions[region];
  const visible = dock.visible[region];
  const tabbed = region === "panel" || variant === "C";
  const activeView = dock.active[region] && views.includes(dock.active[region]!)
    ? dock.active[region]
    : views[0] ?? null;

  const onDragOver = (event: DragEvent<HTMLElement>) => {
    if (!draggedView) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    onDropIntent(region);
  };
  const onDrop = (event: DragEvent<HTMLElement>) => {
    event.preventDefault();
    const viewId = event.dataTransfer.getData("application/x-prisena-workbench-view") as WorkbenchViewId;
    if (viewId in VIEW_META) onMoveView(viewId, region);
  };

  return (
    <section
      className={`dwp-region is-${region} ${visible ? "is-visible" : "is-hidden"} ${tabbed ? "is-tabbed" : "is-stacked"} ${dropRegion === region ? "is-drop-target" : ""}`}
      aria-label={REGION_META[region].label}
      data-dock-region={region}
      onDragEnter={onDragOver}
      onDragOver={onDragOver}
      onDragLeave={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) onDropIntent(null);
      }}
      onDrop={onDrop}
    >
      {visible && views.length > 0 ? (
        <>
          {tabbed && (
            <div className="dwp-region-tabs" role="tablist" aria-label={`${REGION_META[region].label} views`}>
              {views.map((viewId) => (
                <button
                  key={viewId}
                  type="button"
                  role="tab"
                  aria-selected={activeView === viewId}
                  className={activeView === viewId ? "is-active" : ""}
                  onClick={() => onActivate(region, viewId)}
                >
                  <i className={`codicon codicon-${VIEW_META[viewId].icon}`} />
                  {VIEW_META[viewId].title}
                </button>
              ))}
            </div>
          )}
          <div className="dwp-region-body">
            {views.map((viewId) => (
              <DockView
                key={viewId}
                viewId={viewId}
                region={region}
                hidden={tabbed && activeView !== viewId}
                onMoveView={onMoveView}
                onDragStart={onDragStart}
                onDragHover={onDropIntent}
                onDragEnd={onDragEnd}
              />
            ))}
          </div>
        </>
      ) : (
        <div className="dwp-empty-drop">
          <i className="codicon codicon-layout" />
          <strong>{REGION_META[region].label}</strong>
          <span>Drop a Tool View here</span>
        </div>
      )}
    </section>
  );
}

function DockView({
  viewId,
  region,
  hidden,
  onMoveView,
  onDragStart,
  onDragHover,
  onDragEnd,
}: {
  viewId: WorkbenchViewId;
  region: DockRegionId;
  hidden: boolean;
  onMoveView(viewId: WorkbenchViewId, region: DockRegionId): void;
  onDragStart(viewId: WorkbenchViewId): void;
  onDragHover(region: DockRegionId | null): void;
  onDragEnd(): void;
}) {
  const meta = VIEW_META[viewId];
  return (
    <article className={`dwp-view is-${viewId}`} hidden={hidden}>
      <header
        title={`Drag ${meta.title} to another Tool area`}
        onPointerDown={(event) => beginDockViewPointerDrag(
          event,
          viewId,
          onDragStart,
          onDragHover,
          onMoveView,
          onDragEnd,
        )}
      >
        <strong><i className={`codicon codicon-${meta.icon}`} /> {meta.title}</strong>
        <span>{meta.hint}</span>
        <div aria-label={`Move ${meta.title}`}>
          {(Object.keys(REGION_META) as DockRegionId[]).map((target) => (
            <button
              key={target}
              type="button"
              disabled={target === region}
              aria-label={`Move ${meta.title} to ${REGION_META[target].label}`}
              title={`Move to ${REGION_META[target].label}`}
              onClick={() => onMoveView(viewId, target)}
            >
              {REGION_META[target].short.slice(0, 1)}
            </button>
          ))}
        </div>
      </header>
      <div className="dwp-view-content">{renderViewContent(viewId)}</div>
    </article>
  );
}

function beginDockViewPointerDrag(
  event: ReactPointerEvent<HTMLElement>,
  viewId: WorkbenchViewId,
  onDragStart: (viewId: WorkbenchViewId) => void,
  onDragHover: (region: DockRegionId | null) => void,
  onMoveView: (viewId: WorkbenchViewId, region: DockRegionId) => void,
  onDragEnd: () => void,
) {
  if (event.button !== 0 || (event.target as HTMLElement).closest("button")) return;
  event.preventDefault();
  const pointerId = event.pointerId;
  const startX = event.clientX;
  const startY = event.clientY;
  let active = false;

  const regionAt = (clientX: number, clientY: number): DockRegionId | null => {
    const region = document.elementFromPoint(clientX, clientY)
      ?.closest<HTMLElement>("[data-dock-region]")
      ?.dataset.dockRegion;
    return region === "primary" || region === "secondary" || region === "panel"
      ? region
      : null;
  };
  const onMove = (move: PointerEvent) => {
    if (move.pointerId !== pointerId) return;
    if (!active && Math.hypot(move.clientX - startX, move.clientY - startY) >= 5) {
      active = true;
      onDragStart(viewId);
    }
    if (active) onDragHover(regionAt(move.clientX, move.clientY));
  };
  const cleanup = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", onCancel);
  };
  const onUp = (up: PointerEvent) => {
    if (up.pointerId !== pointerId) return;
    const destination = active ? regionAt(up.clientX, up.clientY) : null;
    cleanup();
    if (destination) onMoveView(viewId, destination);
    else onDragEnd();
  };
  const onCancel = (cancel: PointerEvent) => {
    if (cancel.pointerId !== pointerId) return;
    cleanup();
    onDragEnd();
  };

  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
  window.addEventListener("pointercancel", onCancel);
}

function renderViewContent(viewId: WorkbenchViewId): ReactNode {
  if (viewId === "explorer") return <ExplorerMock />;
  if (viewId === "outline") return <OutlineMock />;
  return <EvidenceMock />;
}

function ExplorerMock() {
  return (
    <div className="dwp-tree is-explorer-tree">
      <TreeRow depth={0} icon="chevron-down" label="test-data" strong />
      <TreeRow depth={1} icon="folder-opened" label="paimon" />
      <TreeRow depth={1} icon="database" label="prisena-demo.parquet" selected />
      <TreeRow depth={1} icon="folder" label="samples" />
      <TreeRow depth={0} icon="chevron-right" label="Timeline" strong footer />
      <TreeRow depth={0} icon="chevron-right" label="Rust Dependencies" strong footer />
    </div>
  );
}

function OutlineMock() {
  return (
    <div className="dwp-tree is-outline-tree">
      <TreeRow depth={0} icon="file-binary" label="prisena-demo.parquet" strong />
      <TreeRow depth={1} icon="symbol-file" label="Overview" selected />
      <TreeRow depth={1} icon="symbol-structure" label="Schema" />
      <TreeRow depth={2} icon="symbol-field" label="event_id · INT64" />
      <TreeRow depth={2} icon="symbol-field" label="recorded_at · TIMESTAMP" />
      <TreeRow depth={1} icon="list-tree" label="Row Groups" />
      <TreeRow depth={2} icon="symbol-array" label="Row Group 0" />
      <TreeRow depth={1} icon="terminal" label="Query" />
    </div>
  );
}

function EvidenceMock() {
  return (
    <div className="dwp-evidence-console">
      <div><span>INFO</span><code>Target revision opened</code><time>11:57:28</time></div>
      <div><span>DATA</span><code>50 preview rows retained</code><time>11:57:29</time></div>
      <div><span>PLAN</span><code>DataFusion physical plan captured</code><time>11:57:31</time></div>
      <p>This is a dockable evidence surface. It deliberately has no PTY, shell, or process permission.</p>
    </div>
  );
}

function TreeRow({
  depth,
  icon,
  label,
  strong = false,
  selected = false,
  footer = false,
}: {
  depth: number;
  icon: string;
  label: string;
  strong?: boolean;
  selected?: boolean;
  footer?: boolean;
}) {
  return (
    <button
      type="button"
      className={`${selected ? "is-selected" : ""} ${footer ? "is-footer" : ""}`}
      style={{ "--tree-depth": depth } as React.CSSProperties}
    >
      <i className={`codicon codicon-${icon}`} />
      {strong ? <strong>{label}</strong> : <span>{label}</span>}
    </button>
  );
}

function EditorSurface() {
  return (
    <main className="dwp-editor" aria-label="Editor Area">
      <div className="dwp-editor-tabs" role="tablist" aria-label="Open Tabs">
        <button type="button" role="tab" aria-selected="true" className="is-active">
          <i className="codicon codicon-file-binary" /> prisena-demo.parquet
        </button>
        <button type="button" role="tab" aria-selected="false">
          <i className="codicon codicon-run-all" /> Run #3
        </button>
        <span />
        <button type="button" aria-label="Split editor"><i className="codicon codicon-split-horizontal" /></button>
        <button type="button" aria-label="More editor actions"><i className="codicon codicon-ellipsis" /></button>
      </div>
      <div className="dwp-breadcrumbs">
        <span>prisena-demo.parquet</span><i className="codicon codicon-chevron-right" />
        <span>Overview</span><i className="codicon codicon-chevron-right" />
        <strong>Revision 9b1f…42d0</strong>
      </div>
      <div className="dwp-editor-scroll">
        <header className="dwp-document-title">
          <div className="dwp-file-mark"><i className="codicon codicon-file-binary" /></div>
          <div><span>PARQUET FILE</span><h1>prisena-demo.parquet</h1><p>Local immutable inspection target</p></div>
          <button type="button">Open latest revision</button>
        </header>
        <section className="dwp-summary-band">
          <div><span>ROWS</span><strong>24,576</strong></div>
          <div><span>ROW GROUPS</span><strong>3</strong></div>
          <div><span>COLUMNS</span><strong>8</strong></div>
          <div><span>COMPRESSED</span><strong>1.8 MiB</strong></div>
        </section>
        <section className="dwp-editor-section">
          <h2>Target properties</h2>
          <dl>
            <div><dt>Created by</dt><dd>parquet-rs 58.4.0</dd></div>
            <div><dt>Format version</dt><dd>2.6</dd></div>
            <div><dt>Codec summary</dt><dd>ZSTD · PLAIN · RLE</dd></div>
            <div><dt>Footer bytes</dt><dd>6,842 B</dd></div>
          </dl>
        </section>
        <section className="dwp-editor-section">
          <h2>Structure entry points</h2>
          <div className="dwp-entrypoints"><button>Schema</button><button>Row Groups</button><button>Query</button></div>
        </section>
      </div>
    </main>
  );
}

function DockResizeHandle({
  region,
  value,
  onChange,
}: {
  region: DockRegionId;
  value: number;
  onChange(value: number): void;
}) {
  const vertical = region !== "panel";
  const startResize = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const start = vertical ? event.clientX : event.clientY;
    const startValue = value;
    const direction = region === "primary" ? 1 : -1;
    const onMove = (move: PointerEvent) => {
      const position = vertical ? move.clientX : move.clientY;
      onChange(startValue + ((position - start) * direction));
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  };
  return (
    <div
      className={`dwp-resizer is-${region}`}
      role="separator"
      aria-label={`Resize ${REGION_META[region].label}`}
      aria-orientation={vertical ? "vertical" : "horizontal"}
      aria-valuemin={region === "panel" ? 120 : region === "primary" ? 180 : 200}
      aria-valuemax={region === "panel" ? 410 : 420}
      aria-valuenow={Math.round(value)}
      tabIndex={0}
      onPointerDown={startResize}
      onKeyDown={(event) => {
        const decrement = vertical ? "ArrowLeft" : "ArrowDown";
        const increment = vertical ? "ArrowRight" : "ArrowUp";
        if (event.key !== decrement && event.key !== increment) return;
        event.preventDefault();
        const physicalDirection = event.key === increment ? 1 : -1;
        onChange(value + physicalDirection * 12 * (region === "secondary" ? -1 : 1));
      }}
    ><span /></div>
  );
}

function initialDockState(variant: VariantKey): DockState {
  if (variant === "B") {
    return {
      regions: { primary: ["explorer", "outline"], secondary: [], panel: ["evidence"] },
      visible: { primary: true, secondary: false, panel: false },
      active: { primary: "explorer", secondary: null, panel: "evidence" },
      primaryWidth: 320,
      secondaryWidth: 280,
      panelHeight: 220,
    };
  }
  if (variant === "C") {
    return {
      regions: { primary: ["explorer", "outline"], secondary: ["evidence"], panel: [] },
      visible: { primary: true, secondary: true, panel: false },
      active: { primary: "explorer", secondary: "evidence", panel: null },
      primaryWidth: 270,
      secondaryWidth: 310,
      panelHeight: 230,
    };
  }
  return {
    regions: { primary: ["explorer"], secondary: ["outline"], panel: ["evidence"] },
    visible: { primary: true, secondary: true, panel: true },
    active: { primary: "explorer", secondary: "outline", panel: "evidence" },
    primaryWidth: 292,
    secondaryWidth: 310,
    panelHeight: 220,
  };
}

function moveDockView(
  state: DockState,
  viewId: WorkbenchViewId,
  destination: DockRegionId,
): DockState {
  const origin = findViewRegion(state, viewId);
  const regions = {
    primary: state.regions.primary.filter((item) => item !== viewId),
    secondary: state.regions.secondary.filter((item) => item !== viewId),
    panel: state.regions.panel.filter((item) => item !== viewId),
  };
  regions[destination] = [...regions[destination], viewId];
  const visible = {
    ...state.visible,
    [destination]: true,
  };
  if (origin && origin !== "primary" && regions[origin].length === 0) visible[origin] = false;
  const active = { ...state.active, [destination]: viewId };
  if (origin && origin !== destination && state.active[origin] === viewId) {
    active[origin] = regions[origin][0] ?? null;
  }
  return { ...state, regions, visible, active };
}

function findViewRegion(state: DockState, viewId: WorkbenchViewId): DockRegionId | null {
  return (Object.keys(state.regions) as DockRegionId[]).find(
    (region) => state.regions[region].includes(viewId),
  ) ?? null;
}

function readVariant(): VariantKey {
  const value = new URLSearchParams(window.location.search).get("variant")?.toUpperCase();
  return value === "B" || value === "C" ? value : "A";
}

function clamp(value: number, minimum: number, maximum: number): number {
  return Math.min(maximum, Math.max(minimum, Math.round(value)));
}
