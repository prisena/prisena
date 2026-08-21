import {
  Profiler,
  createContext,
  forwardRef,
  memo,
  useCallback,
  useContext,
  useEffect,
  useImperativeHandle,
  useMemo,
  useReducer,
  useRef,
  useState,
  useSyncExternalStore,
  type Dispatch,
  type ProfilerOnRenderCallback,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
} from "react";
import {
  PrototypeSwitcher,
  type PrototypeVariant,
} from "../PrototypeSwitcher";

type VariantKey = "A" | "B" | "C";
type PaneId = "pane-a" | "pane-b";
type Workload = "columns" | "results" | "preview";

interface FixtureSession {
  id: string;
  title: string;
  revision: string;
  workload: Workload;
  evidenceVersion: number;
}

interface FixturePane {
  id: PaneId;
  tabIds: readonly string[];
  activeTabId: string;
}

interface FixtureState {
  explorerVersion: number;
  splitRatio: number;
  panes: Readonly<Record<PaneId, FixturePane>>;
  sessions: Readonly<Record<string, FixtureSession>>;
}

type FixtureAction =
  | { type: "explorer/refreshed" }
  | { type: "pane/activate-next"; paneId: PaneId }
  | { type: "pane/activate-tab"; paneId: PaneId; sessionId: string }
  | { type: "session/evidence-changed"; sessionId: string }
  | { type: "session/cycle-workload"; sessionId: string }
  | { type: "layout/toggle-ratio" };

interface MeasurementSnapshot {
  version: number;
  renders: Readonly<Record<string, number>>;
  commits: number;
  actualDuration: number;
  lastInteraction: string;
  lastLatency: number | null;
  domCount: number;
}

const VARIANTS: readonly PrototypeVariant<VariantKey>[] = [
  {
    key: "A",
    name: "Stabilized Props",
    stance: "memoized projections, drag state still threads through the Split Tree",
  },
  {
    key: "B",
    name: "Scoped Context",
    stance: "reducer projections by scope; drag and scroll presentation state stay local",
  },
  {
    key: "C",
    name: "Selector Store",
    stance: "fine-grained subscriptions as the performance ceiling and ownership stress test",
  },
] as const;

const PANE_IDS: readonly PaneId[] = ["pane-a", "pane-b"];
const WORKLOADS: readonly Workload[] = ["columns", "results", "preview"];
const COLUMN_CARDS = Array.from({ length: 100 }, (_, index) => index);
const RESULT_ROWS = Array.from({ length: 32 }, (_, index) => index);
const RESULT_COLUMNS = Array.from({ length: 8 }, (_, index) => index);
const PREVIEW_ROWS = Array.from({ length: 18 }, (_, index) => index);
const PREVIEW_COLUMNS = Array.from({ length: 64 }, (_, index) => index);

export function WorkbenchProjectionPrototype() {
  const [variantKey, setVariantKey] = useVariant();
  const [theme, setTheme] = useState<"light" | "dark">("dark");
  const variant = VARIANTS.find((item) => item.key === variantKey) ?? VARIANTS[0];

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    return () => {
      delete document.documentElement.dataset.theme;
    };
  }, [theme]);

  const moveVariant = useCallback((direction: -1 | 1) => {
    const index = VARIANTS.findIndex((item) => item.key === variant.key);
    const next = VARIANTS[(index + direction + VARIANTS.length) % VARIANTS.length];
    setVariantKey(next.key);
  }, [setVariantKey, variant.key]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target;
      if (
        target instanceof HTMLInputElement
        || target instanceof HTMLTextAreaElement
        || (target instanceof HTMLElement && (
          target.isContentEditable
          || target.closest("button, a, [role='tab']") !== null
        ))
      ) return;
      if (event.key === "ArrowLeft") moveVariant(-1);
      if (event.key === "ArrowRight") moveVariant(1);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [moveVariant]);

  return (
    <main className="wrp-prototype">
      <header className="wrp-prototype__header">
        <div>
          <span className="wrp-eyebrow">PROTOTYPE · BROWSER MOCK · THROWAWAY</span>
          <h1>Workbench projection & render-isolation seam</h1>
          <p>
            Same reducer semantics and dense fixture; only the React delivery Interface changes.
          </p>
        </div>
        <button
          type="button"
          className="wrp-theme-toggle"
          onClick={() => setTheme((current) => current === "dark" ? "light" : "dark")}
        >
          {theme === "dark" ? "Light" : "Dark"} mode
        </button>
      </header>

      {variant.key === "A" && <StabilizedPropsVariant key="A" />}
      {variant.key === "B" && <ScopedContextVariant key="B" />}
      {variant.key === "C" && <SelectorStoreVariant key="C" />}

      <PrototypeSwitcher
        current={variant}
        onPrevious={() => moveVariant(-1)}
        onNext={() => moveVariant(1)}
        className="prototype-switcher wrp-switcher"
      />
    </main>
  );
}

function StabilizedPropsVariant() {
  const [state, dispatch] = useReducer(fixtureReducer, undefined, createFixture);
  const [dragTick, setDragTick] = useState(0);
  const metrics = useMemo(() => new MeasurementRecorder(), []);
  const surfaceRef = useRef<HTMLDivElement>(null);
  const actions = useMemo(() => createActions(dispatch), []);
  const run = useMeasuredAction(metrics, surfaceRef);

  const simulateDrag = () => run("24 drag frames", (done) => {
    animateFrames(24, (frame) => setDragTick(frame), done);
  });

  return (
    <ExperimentFrame
      title="A — Stabilized Props"
      description="The reducer projects stable Pane and Session objects and callbacks are memoized. Drag/drop state remains a prop because every recursive Split node needs drop knowledge."
      metrics={metrics}
      surfaceRef={surfaceRef}
      controls={(
        <ScenarioControls
          state={state}
          onExplorer={() => run("refresh Explorer", () => actions.refreshExplorer())}
          onNextTab={() => run("activate next Tab", () => actions.activateNext("pane-a"))}
          onInactive={() => run("mutate inactive Session", () => actions.mutateInactive(state))}
          onResize={() => run("resize Split", () => actions.toggleRatio())}
          onWorkload={() => run("cycle active workload", () => actions.cycleWorkload(state, "pane-a"))}
          onDrag={simulateDrag}
          onReset={() => metrics.reset(surfaceRef.current)}
        />
      )}
    >
      <Profiler id="props-workbench" onRender={metrics.onRender}>
        <PropsWorkbench
          ref={surfaceRef}
          state={state}
          actions={actions}
          dragTick={dragTick}
          metrics={metrics}
        />
      </Profiler>
    </ExperimentFrame>
  );
}

const ExplorerContext = createContext<{ version: number } | null>(null);
const LayoutContext = createContext<{ ratio: number } | null>(null);
const PaneContext = createContext<{
  pane: FixturePane;
  session: FixtureSession;
} | null>(null);
const ActionContext = createContext<FixtureActions | null>(null);

function ScopedContextVariant() {
  const [state, dispatch] = useReducer(fixtureReducer, undefined, createFixture);
  const metrics = useMemo(() => new MeasurementRecorder(), []);
  const surfaceRef = useRef<HTMLDivElement>(null);
  const dragRef = useRef<PresentationLayerHandle>(null);
  const actions = useMemo(() => createActions(dispatch), []);
  const run = useMeasuredAction(metrics, surfaceRef);

  const explorerValue = useMemo(
    () => ({ version: state.explorerVersion }),
    [state.explorerVersion],
  );
  const layoutValue = useMemo(() => ({ ratio: state.splitRatio }), [state.splitRatio]);

  return (
    <ExperimentFrame
      title="B — Scoped Context"
      description="Context distributes reducer-owned projections by scope. Pane providers receive structurally shared values; drag and scroll memory are presentation-only state below the Workspace projection seam."
      metrics={metrics}
      surfaceRef={surfaceRef}
      controls={(
        <ScenarioControls
          state={state}
          onExplorer={() => run("refresh Explorer", () => actions.refreshExplorer())}
          onNextTab={() => run("activate next Tab", () => actions.activateNext("pane-a"))}
          onInactive={() => run("mutate inactive Session", () => actions.mutateInactive(state))}
          onResize={() => run("resize Split", () => actions.toggleRatio())}
          onWorkload={() => run("cycle active workload", () => actions.cycleWorkload(state, "pane-a"))}
          onDrag={() => run("24 drag frames", (done) => dragRef.current?.simulate(done))}
          onReset={() => metrics.reset(surfaceRef.current)}
        />
      )}
    >
      <Profiler id="context-workbench" onRender={metrics.onRender}>
        <ActionContext.Provider value={actions}>
          <div className="wrp-workbench" ref={surfaceRef}>
            <RenderProbe metrics={metrics} name="WorkbenchRoot" />
            <ExplorerContext.Provider value={explorerValue}>
              <ContextExplorer metrics={metrics} />
            </ExplorerContext.Provider>
            <LayoutContext.Provider value={layoutValue}>
              <ContextSplit
                metrics={metrics}
                panes={state.panes}
                sessions={state.sessions}
              />
            </LayoutContext.Provider>
            <PresentationLayer ref={dragRef} metrics={metrics} />
          </div>
        </ActionContext.Provider>
      </Profiler>
    </ExperimentFrame>
  );
}

function SelectorStoreVariant() {
  const store = useMemo(() => new FixtureStore(createFixture()), []);
  const dragStore = useMemo(() => new NumberStore(), []);
  const metrics = useMemo(() => new MeasurementRecorder(), []);
  const surfaceRef = useRef<HTMLDivElement>(null);
  const state = useFixtureSelector(store, identityState);
  const run = useMeasuredAction(metrics, surfaceRef);

  return (
    <ExperimentFrame
      title="C — Selector Store"
      description="Components subscribe to exact reducer slices through useSyncExternalStore. It is the render-isolation ceiling, but deliberately tests the cost of moving the reducer host outside React."
      metrics={metrics}
      surfaceRef={surfaceRef}
      controls={(
        <ScenarioControls
          state={state}
          onExplorer={() => run("refresh Explorer", () => store.dispatch({ type: "explorer/refreshed" }))}
          onNextTab={() => run("activate next Tab", () => store.dispatch({ type: "pane/activate-next", paneId: "pane-a" }))}
          onInactive={() => run("mutate inactive Session", () => store.dispatch({
            type: "session/evidence-changed",
            sessionId: inactiveSessionId(state),
          }))}
          onResize={() => run("resize Split", () => store.dispatch({ type: "layout/toggle-ratio" }))}
          onWorkload={() => run("cycle active workload", () => store.dispatch({
            type: "session/cycle-workload",
            sessionId: state.panes["pane-a"].activeTabId,
          }))}
          onDrag={() => run("24 drag frames", (done) => {
            animateFrames(24, (frame) => dragStore.set(frame), done);
          })}
          onReset={() => metrics.reset(surfaceRef.current)}
        />
      )}
    >
      <Profiler id="selector-workbench" onRender={metrics.onRender}>
        <MemoSelectorWorkbench
          ref={surfaceRef}
          store={store}
          dragStore={dragStore}
          metrics={metrics}
        />
      </Profiler>
    </ExperimentFrame>
  );
}

function ExperimentFrame({
  title,
  description,
  metrics,
  surfaceRef,
  controls,
  children,
}: {
  title: string;
  description: string;
  metrics: MeasurementRecorder;
  surfaceRef: React.RefObject<HTMLDivElement | null>;
  controls: ReactNode;
  children: ReactNode;
}) {
  const snapshot = useMeasurement(metrics);

  useEffect(() => {
    const frame = requestAnimationFrame(() => metrics.reset(surfaceRef.current));
    return () => cancelAnimationFrame(frame);
  }, [metrics, surfaceRef]);

  return (
    <section className="wrp-experiment" aria-labelledby="wrp-experiment-title">
      <div className="wrp-experiment__summary">
        <div>
          <span className="wrp-eyebrow">REACT ARRANGEMENT</span>
          <h2 id="wrp-experiment-title">{title}</h2>
          <p>{description}</p>
        </div>
        <MeasurementPanel snapshot={snapshot} />
      </div>
      {controls}
      <div className="wrp-stage">{children}</div>
    </section>
  );
}

function ScenarioControls({
  state,
  onExplorer,
  onNextTab,
  onInactive,
  onResize,
  onWorkload,
  onDrag,
  onReset,
}: {
  state: FixtureState;
  onExplorer(): void;
  onNextTab(): void;
  onInactive(): void;
  onResize(): void;
  onWorkload(): void;
  onDrag(): void;
  onReset(): void;
}) {
  const active = state.sessions[state.panes["pane-a"].activeTabId];
  return (
    <div className="wrp-scenarios" role="toolbar" aria-label="Render scenarios">
      <button type="button" onClick={onExplorer}>Refresh Explorer</button>
      <button type="button" onClick={onNextTab}>Next Tab A</button>
      <button type="button" onClick={onInactive}>Mutate inactive Session</button>
      <button type="button" onClick={onResize}>Resize Split</button>
      <button type="button" onClick={onWorkload}>Workload: {active.workload}</button>
      <button type="button" onClick={onDrag}>Simulate drag ×24</button>
      <button type="button" className="is-secondary" onClick={onReset}>Reset counters</button>
    </div>
  );
}

const PropsWorkbench = forwardRef<HTMLDivElement, {
  state: FixtureState;
  actions: FixtureActions;
  dragTick: number;
  metrics: MeasurementRecorder;
}>(function PropsWorkbench({ state, actions, dragTick, metrics }, ref) {
  useRenderProbe(metrics, "WorkbenchRoot");
  return (
    <div className="wrp-workbench" ref={ref}>
      <ExplorerVisual version={state.explorerVersion} metrics={metrics} />
      <PropsSplit
        ratio={state.splitRatio}
        panes={state.panes}
        sessions={state.sessions}
        actions={actions}
        dragTick={dragTick}
        metrics={metrics}
      />
      <DragVisual tick={dragTick} metrics={metrics} />
    </div>
  );
});

const PropsSplit = memo(function PropsSplit({
  ratio,
  panes,
  sessions,
  actions,
  dragTick,
  metrics,
}: {
  ratio: number;
  panes: FixtureState["panes"];
  sessions: FixtureState["sessions"];
  actions: FixtureActions;
  dragTick: number;
  metrics: MeasurementRecorder;
}) {
  useRenderProbe(metrics, "SplitTree");
  return (
    <div
      className="wrp-split"
      style={{ gridTemplateColumns: `${ratio}% 1px minmax(0, 1fr)` }}
      data-drag-tick={dragTick}
    >
      {PANE_IDS.map((paneId, index) => {
        const pane = panes[paneId];
        const session = sessions[pane.activeTabId];
        return (
          <div className="wrp-split__slot" key={paneId} style={{ gridColumn: index * 2 + 1 }}>
            <PaneVisual
              pane={pane}
              session={session}
              metrics={metrics}
              dragTick={dragTick}
              onActivateTab={actions.activateTab}
            />
          </div>
        );
      })}
      <div className="wrp-divider" role="separator" aria-orientation="vertical" />
    </div>
  );
});

const ContextExplorer = memo(function ContextExplorer({ metrics }: {
  metrics: MeasurementRecorder;
}) {
  const value = useContext(ExplorerContext);
  if (!value) throw new Error("Missing Explorer projection");
  return <ExplorerVisual version={value.version} metrics={metrics} />;
});

const ContextSplit = memo(function ContextSplit({
  metrics,
  panes,
  sessions,
}: {
  metrics: MeasurementRecorder;
  panes: FixtureState["panes"];
  sessions: FixtureState["sessions"];
}) {
  const layout = useContext(LayoutContext);
  if (!layout) throw new Error("Missing layout projection");
  useRenderProbe(metrics, "SplitTree");
  return (
    <div
      className="wrp-split"
      style={{ gridTemplateColumns: `${layout.ratio}% 1px minmax(0, 1fr)` }}
    >
      {PANE_IDS.map((paneId, index) => {
        const pane = panes[paneId];
        return (
          <div className="wrp-split__slot" key={paneId} style={{ gridColumn: index * 2 + 1 }}>
            <ContextPaneProvider
              pane={pane}
              session={sessions[pane.activeTabId]}
              metrics={metrics}
            />
          </div>
        );
      })}
      <div className="wrp-divider" role="separator" aria-orientation="vertical" />
    </div>
  );
});

const ContextPaneProvider = memo(function ContextPaneProvider({
  pane,
  session,
  metrics,
}: {
  pane: FixturePane;
  session: FixtureSession;
  metrics: MeasurementRecorder;
}) {
  const value = useMemo(() => ({ pane, session }), [pane, session]);
  return (
    <PaneContext.Provider value={value}>
      <ContextPane metrics={metrics} />
    </PaneContext.Provider>
  );
});

const ContextPane = memo(function ContextPane({ metrics }: {
  metrics: MeasurementRecorder;
}) {
  const value = useContext(PaneContext);
  if (!value) throw new Error("Missing Pane projection");
  const actions = useContext(ActionContext);
  if (!actions) throw new Error("Missing Workspace actions");
  return (
    <PaneVisual
      pane={value.pane}
      session={value.session}
      metrics={metrics}
      dragTick={null}
      onActivateTab={actions.activateTab}
    />
  );
});

const SelectorWorkbench = forwardRef<HTMLDivElement, {
  store: FixtureStore;
  dragStore: NumberStore;
  metrics: MeasurementRecorder;
}>(function SelectorWorkbench({ store, dragStore, metrics }, ref) {
  useRenderProbe(metrics, "WorkbenchRoot");
  return (
    <div className="wrp-workbench" ref={ref}>
      <SelectorExplorer store={store} metrics={metrics} />
      <SelectorSplit store={store} metrics={metrics} />
      <SelectorDrag store={dragStore} metrics={metrics} />
    </div>
  );
});

const MemoSelectorWorkbench = memo(SelectorWorkbench);

function SelectorExplorer({ store, metrics }: {
  store: FixtureStore;
  metrics: MeasurementRecorder;
}) {
  const version = useFixtureSelector(store, selectExplorerVersion);
  return <ExplorerVisual version={version} metrics={metrics} />;
}

function SelectorSplit({ store, metrics }: {
  store: FixtureStore;
  metrics: MeasurementRecorder;
}) {
  const ratio = useFixtureSelector(store, selectSplitRatio);
  useRenderProbe(metrics, "SplitTree");
  return (
    <div
      className="wrp-split"
      style={{ gridTemplateColumns: `${ratio}% 1px minmax(0, 1fr)` }}
    >
      {PANE_IDS.map((paneId, index) => (
        <div className="wrp-split__slot" key={paneId} style={{ gridColumn: index * 2 + 1 }}>
          <SelectorPane paneId={paneId} store={store} metrics={metrics} />
        </div>
      ))}
      <div className="wrp-divider" role="separator" aria-orientation="vertical" />
    </div>
  );
}

function SelectorPane({
  paneId,
  store,
  metrics,
}: {
  paneId: PaneId;
  store: FixtureStore;
  metrics: MeasurementRecorder;
}) {
  const pane = useFixtureSelector(store, useMemo(() => (
    (state: FixtureState) => state.panes[paneId]
  ), [paneId]));
  const session = useFixtureSelector(store, useMemo(() => (
    (state: FixtureState) => state.sessions[state.panes[paneId].activeTabId]
  ), [paneId]));
  return (
    <PaneVisual
      pane={pane}
      session={session}
      metrics={metrics}
      dragTick={null}
      onActivateTab={(targetPaneId, sessionId) => store.dispatch({
        type: "pane/activate-tab",
        paneId: targetPaneId,
        sessionId,
      })}
    />
  );
}

function SelectorDrag({ store, metrics }: {
  store: NumberStore;
  metrics: MeasurementRecorder;
}) {
  const tick = useSyncExternalStore(store.subscribe, store.getSnapshot, store.getSnapshot);
  return <DragVisual tick={tick} metrics={metrics} />;
}

const ExplorerVisual = memo(function ExplorerVisual({
  version,
  metrics,
}: {
  version: number;
  metrics: MeasurementRecorder;
}) {
  useRenderProbe(metrics, "Explorer");
  return (
    <aside className="wrp-explorer" aria-label="Workspace Explorer">
      <div className="wrp-explorer__title">
        <strong>Workspace Explorer</strong>
        <span>generation {version}</span>
      </div>
      <div className="wrp-root"><span>▾</span><strong>test-data</strong></div>
      {Array.from({ length: 14 }, (_, index) => (
        <div className="wrp-entry" key={index}>
          <span>{index % 4 === 0 ? "▸" : "◇"}</span>
          <span>{index % 4 === 0 ? `partition-${index}` : `fixture-${index}.parquet`}</span>
        </div>
      ))}
    </aside>
  );
});

const PaneVisual = memo(function PaneVisual({
  pane,
  session,
  metrics,
  dragTick,
  onActivateTab,
}: {
  pane: FixturePane;
  session: FixtureSession;
  metrics: MeasurementRecorder;
  dragTick: number | null;
  onActivateTab?(paneId: PaneId, sessionId: string): void;
}) {
  useRenderProbe(metrics, pane.id === "pane-a" ? "Pane A" : "Pane B");
  const scrollMemory = useRef(new Map<string, number>());
  const activateFromKeyboard = (
    event: ReactKeyboardEvent<HTMLButtonElement>,
    currentIndex: number,
  ) => {
    let targetIndex: number | null = null;
    if (event.key === "ArrowRight") targetIndex = (currentIndex + 1) % pane.tabIds.length;
    if (event.key === "ArrowLeft") targetIndex = (currentIndex - 1 + pane.tabIds.length) % pane.tabIds.length;
    if (event.key === "Home") targetIndex = 0;
    if (event.key === "End") targetIndex = pane.tabIds.length - 1;
    if (targetIndex === null) return;
    event.preventDefault();
    const sessionId = pane.tabIds[targetIndex];
    onActivateTab?.(pane.id, sessionId);
    const tabList = event.currentTarget.parentElement;
    requestAnimationFrame(() => {
      const tabs = tabList?.querySelectorAll<HTMLButtonElement>("button[role='tab']");
      tabs?.[targetIndex]?.focus();
    });
  };
  return (
    <section className="wrp-pane" aria-label={`${pane.id} inspection Pane`} data-drag-tick={dragTick ?? undefined}>
      <div className="wrp-tabs" role="tablist" aria-label={`${pane.id} File Tabs`}>
        {pane.tabIds.map((tabId, index) => (
          <button
            key={tabId}
            type="button"
            role="tab"
            aria-selected={tabId === pane.activeTabId}
            tabIndex={tabId === pane.activeTabId ? 0 : -1}
            className={tabId === pane.activeTabId ? "is-active" : ""}
            data-tab-id={tabId}
            onClick={() => onActivateTab?.(pane.id, tabId)}
            onKeyDown={(event) => activateFromKeyboard(event, index)}
          >
            {tabId.replace("session-", "")}
          </button>
        ))}
      </div>
      <div className="wrp-breadcrumb">
        <span>File</span><i>/</i><span>Row Groups</span><i>/</i><strong>{session.title}</strong>
      </div>
      <EvidenceVisual session={session} metrics={metrics} scrollMemory={scrollMemory.current} />
    </section>
  );
});

const EvidenceVisual = memo(function EvidenceVisual({
  session,
  metrics,
  scrollMemory,
}: {
  session: FixtureSession;
  metrics: MeasurementRecorder;
  scrollMemory: Map<string, number>;
}) {
  useRenderProbe(metrics, session.id.startsWith("session-a") ? "Session A" : "Session B");
  return (
    <div
      className="wrp-evidence"
      onScroll={(event) => scrollMemory.set(session.id, event.currentTarget.scrollTop)}
      data-workload={session.workload}
    >
      <div className="wrp-evidence__heading">
        <div>
          <span className="wrp-eyebrow">REVISION-BOUND MOCK EVIDENCE</span>
          <h3>{session.title}</h3>
        </div>
        <span>{session.revision} · update {session.evidenceVersion}</span>
      </div>
      {session.workload === "columns" && <ColumnCards />}
      {session.workload === "results" && <ResultWindow />}
      {session.workload === "preview" && <PreviewWindow />}
    </div>
  );
});

function ColumnCards() {
  return (
    <div className="wrp-columns" aria-label="100 Column Chunk cards">
      {COLUMN_CARDS.map((index) => (
        <article className="wrp-column-card" key={index}>
          <header><strong>Column {index}</strong><span>ZSTD</span></header>
          <dl>
            <div><dt>Path</dt><dd>payload.field_{index}</dd></div>
            <div><dt>Values</dt><dd>{12_400 + index}</dd></div>
            <div><dt>Compressed</dt><dd>{88 + index} KiB</dd></div>
            <div><dt>Pages</dt><dd>{4 + index % 7}</dd></div>
          </dl>
        </article>
      ))}
    </div>
  );
}

function ResultWindow() {
  return (
    <div className="wrp-table" role="table" aria-rowcount={501} aria-colcount={8}>
      <div className="wrp-table__note">500 retained result rows · 32-row virtual window mounted</div>
      {RESULT_ROWS.map((row) => (
        <div className="wrp-table__row" role="row" key={row}>
          {RESULT_COLUMNS.map((column) => (
            <span role="cell" key={column}>r{row + 208}c{column}</span>
          ))}
        </div>
      ))}
    </div>
  );
}

function PreviewWindow() {
  return (
    <div className="wrp-preview" role="table" aria-rowcount={101} aria-colcount={64}>
      <div className="wrp-table__note">100 × 64 inline Preview · 18-row virtual window mounted</div>
      {PREVIEW_ROWS.map((row) => (
        <div className="wrp-preview__row" role="row" key={row}>
          {PREVIEW_COLUMNS.map((column) => (
            <span role="cell" key={column}>{row}:{column}</span>
          ))}
        </div>
      ))}
    </div>
  );
}

const DragVisual = memo(function DragVisual({
  tick,
  metrics,
}: {
  tick: number;
  metrics: MeasurementRecorder;
}) {
  useRenderProbe(metrics, "DragLayer");
  return (
    <div className={`wrp-drag-layer${tick > 0 && tick < 24 ? " is-active" : ""}`} aria-hidden="true">
      <span style={{ transform: `translateX(${Math.min(tick, 24) * 4}px)` }}>Moving Tab · frame {tick}</span>
    </div>
  );
});

interface PresentationLayerHandle {
  simulate(done: () => void): void;
}

const PresentationLayer = forwardRef<PresentationLayerHandle, {
  metrics: MeasurementRecorder;
}>(function PresentationLayer({ metrics }, ref) {
  const [tick, setTick] = useState(0);
  useImperativeHandle(ref, () => ({
    simulate(done) {
      animateFrames(24, setTick, done);
    },
  }), []);
  return <DragVisual tick={tick} metrics={metrics} />;
});

function MeasurementPanel({ snapshot }: { snapshot: MeasurementSnapshot }) {
  const renderRows = Object.entries(snapshot.renders)
    .sort(([left], [right]) => left.localeCompare(right));
  return (
    <aside className="wrp-measurements" aria-label="React measurements">
      <div className="wrp-measurements__headline">
        <div><span>Commits</span><strong>{snapshot.commits}</strong></div>
        <div><span>Actual duration</span><strong>{snapshot.actualDuration.toFixed(1)} ms</strong></div>
        <div><span>DOM</span><strong>{snapshot.domCount}</strong></div>
        <div><span>Last action</span><strong>{snapshot.lastLatency === null ? "—" : `${snapshot.lastLatency.toFixed(1)} ms`}</strong></div>
      </div>
      <p>{snapshot.lastInteraction || "Counters reset; choose one scenario."}</p>
      <div className="wrp-render-grid">
        {renderRows.map(([name, count]) => <span key={name}>{name} <b>{count}</b></span>)}
      </div>
    </aside>
  );
}

function RenderProbe({ metrics, name }: {
  metrics: MeasurementRecorder;
  name: string;
}) {
  useRenderProbe(metrics, name);
  return null;
}

function useRenderProbe(metrics: MeasurementRecorder, name: string) {
  metrics.bumpRender(name);
}

class MeasurementRecorder {
  private listeners = new Set<() => void>();
  private snapshot: MeasurementSnapshot = {
    version: 0,
    renders: {},
    commits: 0,
    actualDuration: 0,
    lastInteraction: "",
    lastLatency: null,
    domCount: 0,
  };

  readonly subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  readonly getSnapshot = () => this.snapshot;

  readonly onRender: ProfilerOnRenderCallback = (
    _id,
    _phase,
    actualDuration,
  ) => {
    this.snapshot = {
      ...this.snapshot,
      version: this.snapshot.version + 1,
      commits: this.snapshot.commits + 1,
      actualDuration: this.snapshot.actualDuration + actualDuration,
    };
    this.emit();
  };

  bumpRender(name: string) {
    this.snapshot = {
      ...this.snapshot,
      renders: {
        ...this.snapshot.renders,
        [name]: (this.snapshot.renders[name] ?? 0) + 1,
      },
    };
  }

  reset(surface: HTMLDivElement | null) {
    this.snapshot = {
      version: this.snapshot.version + 1,
      renders: {},
      commits: 0,
      actualDuration: 0,
      lastInteraction: "",
      lastLatency: null,
      domCount: surface?.querySelectorAll("*").length ?? 0,
    };
    this.emit();
  }

  interaction(label: string, startedAt: number, surface: HTMLDivElement | null) {
    this.snapshot = {
      ...this.snapshot,
      version: this.snapshot.version + 1,
      lastInteraction: label,
      lastLatency: performance.now() - startedAt,
      domCount: surface?.querySelectorAll("*").length ?? 0,
    };
    this.emit();
  }

  private emit() {
    for (const listener of this.listeners) listener();
  }
}

function useMeasurement(metrics: MeasurementRecorder) {
  return useSyncExternalStore(
    metrics.subscribe,
    metrics.getSnapshot,
    metrics.getSnapshot,
  );
}

function useMeasuredAction(
  metrics: MeasurementRecorder,
  surfaceRef: React.RefObject<HTMLDivElement | null>,
) {
  return useCallback((
    label: string,
    action: ((done: () => void) => void) | (() => void),
  ) => {
    const startedAt = performance.now();
    let finished = false;
    const done = () => {
      if (finished) return;
      finished = true;
      requestAnimationFrame(() => requestAnimationFrame(() => {
        metrics.interaction(label, startedAt, surfaceRef.current);
      }));
    };
    if (action.length > 0) {
      (action as (done: () => void) => void)(done);
    } else {
      (action as () => void)();
      done();
    }
  }, [metrics, surfaceRef]);
}

interface FixtureActions {
  refreshExplorer(): void;
  activateNext(paneId: PaneId): void;
  activateTab(paneId: PaneId, sessionId: string): void;
  mutateInactive(state: FixtureState): void;
  toggleRatio(): void;
  cycleWorkload(state: FixtureState, paneId: PaneId): void;
}

function createActions(dispatch: Dispatch<FixtureAction>): FixtureActions {
  return {
    refreshExplorer() {
      dispatch({ type: "explorer/refreshed" });
    },
    activateNext(paneId) {
      dispatch({ type: "pane/activate-next", paneId });
    },
    activateTab(paneId, sessionId) {
      dispatch({ type: "pane/activate-tab", paneId, sessionId });
    },
    mutateInactive(state) {
      dispatch({ type: "session/evidence-changed", sessionId: inactiveSessionId(state) });
    },
    toggleRatio() {
      dispatch({ type: "layout/toggle-ratio" });
    },
    cycleWorkload(state, paneId) {
      dispatch({
        type: "session/cycle-workload",
        sessionId: state.panes[paneId].activeTabId,
      });
    },
  };
}

function fixtureReducer(state: FixtureState, action: FixtureAction): FixtureState {
  switch (action.type) {
    case "explorer/refreshed":
      return { ...state, explorerVersion: state.explorerVersion + 1 };
    case "layout/toggle-ratio":
      return { ...state, splitRatio: state.splitRatio === 50 ? 58 : 50 };
    case "pane/activate-next": {
      const pane = state.panes[action.paneId];
      const index = pane.tabIds.indexOf(pane.activeTabId);
      const activeTabId = pane.tabIds[(index + 1) % pane.tabIds.length];
      return {
        ...state,
        panes: {
          ...state.panes,
          [action.paneId]: { ...pane, activeTabId },
        },
      };
    }
    case "pane/activate-tab": {
      const pane = state.panes[action.paneId];
      if (!pane.tabIds.includes(action.sessionId) || pane.activeTabId === action.sessionId) {
        return state;
      }
      return {
        ...state,
        panes: {
          ...state.panes,
          [action.paneId]: { ...pane, activeTabId: action.sessionId },
        },
      };
    }
    case "session/evidence-changed": {
      const session = state.sessions[action.sessionId];
      if (!session) return state;
      return {
        ...state,
        sessions: {
          ...state.sessions,
          [action.sessionId]: {
            ...session,
            evidenceVersion: session.evidenceVersion + 1,
          },
        },
      };
    }
    case "session/cycle-workload": {
      const session = state.sessions[action.sessionId];
      if (!session) return state;
      const index = WORKLOADS.indexOf(session.workload);
      return {
        ...state,
        sessions: {
          ...state.sessions,
          [action.sessionId]: {
            ...session,
            workload: WORKLOADS[(index + 1) % WORKLOADS.length],
          },
        },
      };
    }
  }
}

function createFixture(): FixtureState {
  const sessions: Record<string, FixtureSession> = {};
  const panes = {} as Record<PaneId, FixturePane>;
  PANE_IDS.forEach((paneId, paneIndex) => {
    const prefix = paneId === "pane-a" ? "a" : "b";
    const tabIds = Array.from({ length: 12 }, (_, index) => {
      const id = `session-${prefix}-${index + 1}`;
      sessions[id] = {
        id,
        title: `part-${paneIndex}-${String(index + 1).padStart(2, "0")}.parquet`,
        revision: `rev-${prefix}${index + 1}-9f2c`,
        workload: index % 3 === 0 ? "columns" : index % 3 === 1 ? "results" : "preview",
        evidenceVersion: 1,
      };
      return id;
    });
    panes[paneId] = { id: paneId, tabIds, activeTabId: tabIds[0] };
  });
  return {
    explorerVersion: 7,
    splitRatio: 50,
    panes,
    sessions,
  };
}

function inactiveSessionId(state: FixtureState) {
  const pane = state.panes["pane-a"];
  return pane.tabIds.find((id) => id !== pane.activeTabId) ?? pane.activeTabId;
}

class FixtureStore {
  private listeners = new Set<() => void>();
  constructor(private state: FixtureState) {}
  readonly subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };
  readonly getSnapshot = () => this.state;
  dispatch(action: FixtureAction) {
    const next = fixtureReducer(this.state, action);
    if (next === this.state) return;
    this.state = next;
    for (const listener of this.listeners) listener();
  }
}

class NumberStore {
  private value = 0;
  private listeners = new Set<() => void>();
  readonly subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };
  readonly getSnapshot = () => this.value;
  set(value: number) {
    if (value === this.value) return;
    this.value = value;
    for (const listener of this.listeners) listener();
  }
}

function useFixtureSelector<T>(
  store: FixtureStore,
  selector: (state: FixtureState) => T,
) {
  const getSnapshot = useCallback(() => selector(store.getSnapshot()), [selector, store]);
  return useSyncExternalStore(store.subscribe, getSnapshot, getSnapshot);
}

function identityState(state: FixtureState) {
  return state;
}

function selectExplorerVersion(state: FixtureState) {
  return state.explorerVersion;
}

function selectSplitRatio(state: FixtureState) {
  return state.splitRatio;
}

function animateFrames(
  count: number,
  update: (frame: number) => void,
  done: () => void,
) {
  let frame = 0;
  const step = () => {
    frame += 1;
    update(frame);
    if (frame >= count) {
      done();
      return;
    }
    requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

function useVariant(): [VariantKey, (variant: VariantKey) => void] {
  const read = (): VariantKey => {
    const value = new URLSearchParams(window.location.search).get("variant");
    return value === "B" || value === "C" ? value : "A";
  };
  const [variant, setVariantState] = useState<VariantKey>(read);
  const setVariant = useCallback((next: VariantKey) => {
    const url = new URL(window.location.href);
    url.searchParams.set("variant", next);
    window.history.replaceState({}, "", url);
    setVariantState(next);
  }, []);
  return [variant, setVariant];
}
