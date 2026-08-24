// Three navigation variants for Paimon Deep Inspection, switchable through
// ?variant=A|B|C inside Prisena's existing Workbench host.
// PROTOTYPE ONLY: in-memory Browser Mock evidence, no native bridge or mutation.

import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { mockPaimonOverview } from "../../src/mockData";
import type { PaimonTableOverview } from "../../src/types";
import {
  createWorkbenchLayout,
  projectWorkbenchLayout,
  transitionWorkbenchLayout,
  type WorkbenchLayoutProjection,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
  type WorkbenchViewId,
} from "../../src/workbenchLayout";
import { AppChrome } from "../../src/components/workbench/AppChrome";
import { WorkbenchDockHost } from "../../src/components/workbench/WorkbenchDockHost";
import { WorkbenchLayoutControls } from "../../src/components/workbench/WorkbenchLayoutControls";
import { AppearanceMenu } from "../../src/components/overlays/AppearanceMenu";
import { StatusBar } from "../../src/components/workbench/StatusBar";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import {
  PrototypeSwitcher,
  type PrototypeVariant,
} from "../PrototypeSwitcher";

type VariantKey = "A" | "B" | "C";
type FileRoute = "current" | "history" | "change" | "layout" | "physical";
type ScenarioKey = FileRoute | "scan";
type ArtifactKind = "avro" | "dv" | "hash";
type FileTabId =
  | "file-head"
  | "file-history"
  | "file-avro"
  | "file-dv"
  | "file-hash";

interface FileTab {
  id: FileTabId;
  kind: "file";
  label: string;
  sessionId: string;
}

interface RunTab {
  id: "run-pruned";
  kind: "run";
  label: string;
  sessionId: "session-partitioned-head";
  runId: "run-mock-east-id-2";
}

type PrototypeTab = FileTab | RunTab;

interface FileSpec {
  tab: FileTab;
  sourceName: string;
  branch: "main";
  snapshotId: number;
  schemaId: number;
  revision: string;
  purpose: string;
}

interface PrototypeState {
  tabs: PrototypeTab[];
  activeTabId: PrototypeTab["id"];
  routes: Partial<Record<FileTabId, FileRoute>>;
  artifact: ArtifactKind;
  selectedPartition: "east" | "west";
  selectedBucket: 0 | 1;
}

const VARIANTS: ReadonlyArray<PrototypeVariant<VariantKey>> = [
  {
    key: "A",
    name: "Evidence Spine",
    stance: "Explanation → provenance → bounded authority",
  },
  {
    key: "B",
    name: "Question Canvas",
    stance: "Start from the diagnostic question",
  },
  {
    key: "C",
    name: "Dense Navigator",
    stance: "Expert master/detail evidence ledger",
  },
];

const HEAD_TAB: FileTab = {
  id: "file-head",
  kind: "file",
  label: "partitioned_buckets",
  sessionId: "session-partitioned-head",
};

const HISTORY_TAB: FileTab = {
  id: "file-history",
  kind: "file",
  label: "partitioned_buckets · s1",
  sessionId: "session-partitioned-s1",
};

const RUN_TAB: RunTab = {
  id: "run-pruned",
  kind: "run",
  label: "Run 01 · east/id=2",
  sessionId: "session-partitioned-head",
  runId: "run-mock-east-id-2",
};

const ARTIFACT_TABS: Record<ArtifactKind, FileTab> = {
  avro: {
    id: "file-avro",
    kind: "file",
    label: "avro_append",
    sessionId: "session-avro-head",
  },
  dv: {
    id: "file-dv",
    kind: "file",
    label: "pk_dv · s4",
    sessionId: "session-pk-dv-s4",
  },
  hash: {
    id: "file-hash",
    kind: "file",
    label: "dynamic_pk",
    sessionId: "session-dynamic-head",
  },
};

const FILE_SPECS: Record<FileTabId, FileSpec> = {
  "file-head": {
    tab: HEAD_TAB,
    sourceName: "partitioned_buckets",
    branch: "main",
    snapshotId: 3,
    schemaId: 0,
    revision: "main@snapshot-3·schema-0",
    purpose: "Current Revision Account and partition/bucket diagnosis",
  },
  "file-history": {
    tab: HISTORY_TAB,
    sourceName: "partitioned_buckets",
    branch: "main",
    snapshotId: 1,
    schemaId: 0,
    revision: "main@snapshot-1·schema-0",
    purpose: "Independent historical Session opened from retained inventory",
  },
  "file-avro": {
    tab: ARTIFACT_TABS.avro,
    sourceName: "avro_append",
    branch: "main",
    snapshotId: 2,
    schemaId: 0,
    revision: "main@snapshot-2·schema-0",
    purpose: "Avro child structure and Physical File Rows",
  },
  "file-dv": {
    tab: ARTIFACT_TABS.dv,
    sourceName: "pk_dv",
    branch: "main",
    snapshotId: 4,
    schemaId: 0,
    revision: "main@snapshot-4·schema-0",
    purpose: "Historical non-empty deletion-vector declaration",
  },
  "file-hash": {
    tab: ARTIFACT_TABS.hash,
    sourceName: "dynamic_pk",
    branch: "main",
    snapshotId: 1,
    schemaId: 0,
    revision: "main@snapshot-1·schema-0",
    purpose: "Dynamic buckets and HASH payload shards",
  },
};

const INITIAL_STATE: PrototypeState = {
  tabs: [HEAD_TAB, RUN_TAB],
  activeTabId: HEAD_TAB.id,
  routes: { "file-head": "current" },
  artifact: "dv",
  selectedPartition: "east",
  selectedBucket: 0,
};

const isDevelopment = import.meta.env.DEV;

export function PaimonDeepInspectionPrototype() {
  const [variant, setVariant] = useState<VariantKey>(readVariant);
  const [workspace, setWorkspace] = useState<PrototypeState>(INITIAL_STATE);
  const [dockState, setDockState] = useState<WorkbenchLayoutState>(
    createWorkbenchLayout,
  );
  const [viewport, setViewport] = useState({ width: 1280, height: 720 });
  const rootRef = useRef<HTMLDivElement>(null);

  const activeTab = workspace.tabs.find(
    (tab) => tab.id === workspace.activeTabId,
  ) ?? workspace.tabs[0];
  const activeSpec = activeTab.kind === "file"
    ? FILE_SPECS[activeTab.id]
    : FILE_SPECS["file-head"];
  const activeRoute: FileRoute = activeTab.kind === "file"
    ? workspace.routes[activeTab.id] ?? "current"
    : "current";
  const scenario: ScenarioKey = activeTab.kind === "run" ? "scan" : activeRoute;

  const availableViews: readonly WorkbenchViewId[] = activeTab.kind === "run"
    ? ["workspaceExplorer", "activeTabOutline", "runResult"]
    : ["workspaceExplorer", "activeTabOutline", "evidence", "preview"];
  const projection = useMemo(
    () => projectLayoutOrMinimum(dockState, viewport, availableViews),
    [availableViews, dockState, viewport],
  );

  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    const update = () => {
      const bounds = root.getBoundingClientRect();
      if (bounds.width > 0 && bounds.height > 0) {
        setViewport({ width: bounds.width, height: bounds.height });
      }
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(root);
    return () => observer.disconnect();
  }, []);

  const transitionDock = useCallback((transition: WorkbenchLayoutTransition) => {
    setDockState((current) => {
      const outcome = transitionWorkbenchLayout(current, transition);
      return outcome.ok ? outcome.state : current;
    });
  }, []);

  const selectVariant = useCallback((next: VariantKey) => {
    const url = new URL(window.location.href);
    url.searchParams.set("variant", next);
    window.history.replaceState(null, "", url);
    setVariant(next);
  }, []);

  const cycleVariant = useCallback((offset: number) => {
    const index = VARIANTS.findIndex((item) => item.key === variant);
    const next = VARIANTS[(index + offset + VARIANTS.length) % VARIANTS.length];
    selectVariant(next.key);
  }, [selectVariant, variant]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      const target = event.target as HTMLElement | null;
      if (target?.closest(
        "input, textarea, select, button, [contenteditable='true'], [role='tab'], [role='treeitem'], [role='separator']",
      )) return;
      event.preventDefault();
      cycleVariant(event.key === "ArrowRight" ? 1 : -1);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [cycleVariant]);

  useEffect(() => {
    const onPopState = () => setVariant(readVariant());
    window.addEventListener("popstate", onPopState);
    return () => window.removeEventListener("popstate", onPopState);
  }, []);

  const activateFileRoute = useCallback((tabId: FileTabId, route: FileRoute) => {
    setWorkspace((current) => ({
      ...current,
      activeTabId: tabId,
      routes: { ...current.routes, [tabId]: route },
    }));
  }, []);

  const ensureTab = useCallback((tab: PrototypeTab, route?: FileRoute) => {
    setWorkspace((current) => ({
      ...current,
      tabs: current.tabs.some((candidate) => candidate.id === tab.id)
        ? current.tabs
        : [...current.tabs, tab],
      activeTabId: tab.id,
      routes: tab.kind === "file" && route
        ? { ...current.routes, [tab.id]: route }
        : current.routes,
    }));
  }, []);

  const openHistoricalSession = useCallback((route: FileRoute = "current") => {
    ensureTab(HISTORY_TAB, route);
  }, [ensureTab]);

  const selectArtifact = useCallback((artifact: ArtifactKind) => {
    const tab = ARTIFACT_TABS[artifact];
    setWorkspace((current) => ({
      ...current,
      artifact,
      tabs: current.tabs.some((candidate) => candidate.id === tab.id)
        ? current.tabs
        : [...current.tabs, tab],
      activeTabId: tab.id,
      routes: { ...current.routes, [tab.id]: "physical" },
    }));
    transitionDock({ type: "view.reveal", view: artifact === "avro" ? "preview" : "evidence" });
  }, [transitionDock]);

  // This callback belongs only to the explicitly labelled global fixture
  // walkthrough. File-local Outline navigation uses `activateFileRoute`
  // directly and never passes through these cross-Tab fixture choices.
  const selectWalkthroughScenario = useCallback((next: ScenarioKey) => {
    if (next === "scan") {
      ensureTab(RUN_TAB);
      transitionDock({ type: "view.reveal", view: "runResult" });
      return;
    }
    if (next === "change") {
      openHistoricalSession("change");
      transitionDock({ type: "view.reveal", view: "evidence" });
      return;
    }
    if (next === "physical") {
      selectArtifact(workspace.artifact);
      return;
    }
    if (next === "current") {
      activateFileRoute(
        activeTab.kind === "file" ? activeTab.id : HEAD_TAB.id,
        "current",
      );
      transitionDock({ type: "view.reveal", view: "evidence" });
      return;
    }
    // History and partition/bucket are fixture-specific walkthrough jumps.
    // Their visible controls name partitioned_buckets before changing Tabs.
    activateFileRoute(HEAD_TAB.id, next);
    transitionDock({
      type: "view.reveal",
      view: next === "layout" ? "preview" : "evidence",
    });
  }, [
    activateFileRoute,
    activeTab,
    ensureTab,
    openHistoricalSession,
    selectArtifact,
    transitionDock,
    workspace.artifact,
  ]);

  const closeTab = useCallback((tabId: PrototypeTab["id"]) => {
    if (tabId === HEAD_TAB.id) return;
    setWorkspace((current) => {
      const tabs = current.tabs.filter((tab) => tab.id !== tabId);
      return {
        ...current,
        tabs,
        activeTabId: current.activeTabId === tabId ? HEAD_TAB.id : current.activeTabId,
      };
    });
  }, []);

  const overview = useMemo<PaimonTableOverview>(() => ({
    ...mockPaimonOverview,
    sessionId: activeSpec.tab.sessionId,
    sourceName: activeSpec.sourceName,
    sourcePath: `/Browser Mock/warehouse/${activeSpec.sourceName}`,
    sourceRevision: activeSpec.revision,
    branch: activeSpec.branch,
    snapshotId: activeSpec.snapshotId,
    schemaId: activeSpec.schemaId,
    partitionKeys: activeSpec.sourceName === "partitioned_buckets" ? ["region"] : [],
    warnings: [
      "PROTOTYPE / Browser Mock only. No native source, decoder, planner, or remote request was used.",
    ],
  }), [activeSpec]);

  const currentVariant = VARIANTS.find((item) => item.key === variant)
    ?? VARIANTS[0];
  const variantProps: VariantProps = {
    state: workspace,
    activeTab,
    activeSpec,
    activeRoute,
    scenario,
    onWalkthrough: selectWalkthroughScenario,
    onFileRoute: activateFileRoute,
    onOpenHistorical: openHistoricalSession,
    onOpenChange: () => openHistoricalSession("change"),
    onArtifact: selectArtifact,
    onPartition(partition) {
      setWorkspace((current) => ({ ...current, selectedPartition: partition }));
    },
    onBucket(bucket) {
      setWorkspace((current) => ({ ...current, selectedBucket: bucket }));
    },
  };

  return (
    <div ref={rootRef} className="prototype-root pdi-prototype-root">
      <div className="inspector-workbench pdi-workbench" data-variant={variant}>
        <AppChrome
          center={(
            <div className="pdi-command-center" role="status">
              <WorkbenchIcon name="paimon" />
              <strong>Paimon Deep Inspection</strong>
              <span>{currentVariant.name}</span>
            </div>
          )}
          actions={(
            <>
              <WorkbenchLayoutControls
                projection={projection}
                onTransition={transitionDock}
              />
              <AppearanceMenu />
            </>
          )}
        />

        <WorkbenchDockHost
          state={dockState}
          projection={projection}
          onTransition={transitionDock}
          activity={(
            <PrototypeActivity
              explorerVisible={projection.regions.primarySidebar.visible}
              onToggle={() => transitionDock(
                projection.regions.primarySidebar.visible
                  ? { type: "region.toggle", region: "primarySidebar" }
                  : { type: "view.reveal", view: "workspaceExplorer" },
              )}
            />
          )}
          editor={(
            <PrototypeEditor
              variant={variant}
              tabs={workspace.tabs}
              activeTab={activeTab}
              route={activeRoute}
              onActivate={(tabId) => setWorkspace((current) => ({
                ...current,
                activeTabId: tabId,
              }))}
              onClose={closeTab}
            >
              <PrototypeBanner />
              <ScenarioRail
                active={scenario}
                activeTab={activeTab}
                activeSpec={activeSpec}
                artifact={workspace.artifact}
                onSelect={selectWalkthroughScenario}
              />
              {variant === "A" && <VariantA {...variantProps} />}
              {variant === "B" && <VariantB {...variantProps} />}
              {variant === "C" && <VariantC {...variantProps} />}
            </PrototypeEditor>
          )}
          renderView={(view) => {
            if (view === "workspaceExplorer") {
              return (
                <PrototypeExplorer
                  activeSpec={activeSpec}
                  onOpenCurrent={() => activateFileRoute(HEAD_TAB.id, "current")}
                  onArtifact={selectArtifact}
                />
              );
            }
            if (view === "activeTabOutline") {
              return (
                <PrototypeOutline
                  activeTab={activeTab}
                  route={activeRoute}
                  onRunScan={() => ensureTab(RUN_TAB)}
                  onFileRoute={activateFileRoute}
                />
              );
            }
            if (view === "evidence") {
              return (
                <PrototypeEvidence
                  activeTab={activeTab}
                  spec={activeSpec}
                  route={activeRoute}
                />
              );
            }
            if (view === "preview") {
              return (
                <PrototypePreview
                  spec={activeSpec}
                  route={activeRoute}
                  artifact={workspace.artifact}
                />
              );
            }
            if (view === "runResult") return <PrototypeRunResult />;
            if (view === "physicalEntries") {
              return (
                <ToolEmpty
                  title="Not admitted"
                  detail="Physical entries remains reserved for an explicitly introspected Parquet Page; none is active in this prototype state."
                />
              );
            }
            return assertNever(view);
          }}
        />

        <StatusBar overview={overview} queryRunning={false} browserPreview />
      </div>

      {isDevelopment && (
        <PrototypeSwitcher
          current={currentVariant}
          onPrevious={() => cycleVariant(-1)}
          onNext={() => cycleVariant(1)}
          className="pdi-switcher"
        />
      )}
    </div>
  );
}

interface VariantProps {
  state: PrototypeState;
  activeTab: PrototypeTab;
  activeSpec: FileSpec;
  activeRoute: FileRoute;
  scenario: ScenarioKey;
  onWalkthrough(scenario: ScenarioKey): void;
  onFileRoute(tabId: FileTabId, route: FileRoute): void;
  onOpenHistorical(route?: FileRoute): void;
  onOpenChange(): void;
  onArtifact(artifact: ArtifactKind): void;
  onPartition(partition: "east" | "west"): void;
  onBucket(bucket: 0 | 1): void;
}

function VariantA(props: VariantProps) {
  return (
    <div className="pdi-variant pdi-variant-a">
      <aside className="pdi-explanation-spine" aria-label="Evidence explanation spine">
        <span className="pdi-kicker">WHY THIS CLAIM HOLDS</span>
        {spineFor(props.scenario).map((step, index) => (
          <div className="pdi-spine-step" key={step.title}>
            <span>{index + 1}</span>
            <div>
              <strong>{step.title}</strong>
              <small>{step.detail}</small>
            </div>
          </div>
        ))}
        <div className="pdi-spine-limit">
          <strong>Causal limit</strong>
          <span>{limitFor(props.scenario)}</span>
        </div>
      </aside>
      <section className="pdi-route-stage">
        <RouteHeading {...props} mode="spine" />
        <RouteEvidence {...props} presentation="spine" />
      </section>
    </div>
  );
}

function VariantB(props: VariantProps) {
  const physicalTarget = artifactSpec(props.state.artifact).sourceName;
  return (
    <div className="pdi-variant pdi-variant-b">
      <ul className="pdi-question-grid" aria-label="Diagnostic questions">
        <QuestionCard
          active={["current", "history", "change", "layout"].includes(props.scenario)}
          icon="snapshot"
          title="Why does this table look like this?"
          detail="Current state, history, partitions, buckets, and revision change"
          action={`Open current ${props.activeSpec.sourceName}`}
          onClick={() => props.activeTab.kind === "file"
            ? props.onFileRoute(props.activeTab.id, "current")
            : props.onWalkthrough("current")}
        />
        <QuestionCard
          active={props.scenario === "scan"}
          icon="plan"
          title="Why did this Run scan these files?"
          detail="One immutable Run's pushed input, planning funnel, and limits"
          action="Switch to Run 01"
          onClick={() => props.onWalkthrough("scan")}
        />
        <QuestionCard
          active={props.scenario === "physical"}
          icon="introspect"
          title="What is inside this artifact?"
          detail="Format-native Avro, DV, and HASH detail with bounded authority"
          action={props.activeTab.kind === "file" && isArtifactTab(props.activeTab.id)
            ? `Open in ${props.activeSpec.sourceName}`
            : `Open ${physicalTarget} fixture`}
          onClick={() => props.onWalkthrough("physical")}
        />
      </ul>
      <section className="pdi-question-answer">
        <RouteHeading {...props} mode="question" />
        <div className="pdi-causal-chain" aria-label="Mock evidence chain">
          {spineFor(props.scenario).map((step, index) => (
            <div className="pdi-cause-node" key={step.title}>
              <small>{index === 0 ? "QUESTION INPUT" : index === 1 ? "EVIDENCE" : "ANSWER"}</small>
              <strong>{step.title}</strong>
              <span>{step.detail}</span>
            </div>
          ))}
        </div>
        <RouteEvidence {...props} presentation="canvas" />
      </section>
    </div>
  );
}

function VariantC(props: VariantProps) {
  const rows = denseRowsFor(props);
  return (
    <div className="pdi-variant pdi-variant-c">
      <nav className="pdi-dense-index" aria-label="Diagnostic ledger index">
        <span className="pdi-kicker">LEDGER</span>
        {SCENARIOS.map((item) => (
          <button
            key={item.key}
            type="button"
            className={props.scenario === item.key ? "is-active" : ""}
            onClick={() => props.onWalkthrough(item.key)}
          >
            <WorkbenchIcon name={item.icon} />
            <span>{item.short}<small>{scenarioTarget(item.key, props.activeTab, props.activeSpec, props.state.artifact)}</small></span>
          </button>
        ))}
      </nav>
      <section className="pdi-dense-ledger">
        <RouteHeading {...props} mode="dense" />
        <div className="pdi-ledger-table" role="table" aria-label="Dense mock evidence ledger">
          <div className="pdi-ledger-header" role="row">
            <span role="columnheader">Evidence</span>
            <span role="columnheader">Value</span>
            <span role="columnheader">Provenance</span>
            <span role="columnheader">Coverage</span>
          </div>
          {rows.map((row) => (
            <button type="button" role="row" key={row.term}>
              <strong role="cell">{row.term}</strong>
              <code role="cell">{row.value}</code>
              <span role="cell">{row.provenance}</span>
              <span role="cell" className={`pdi-status is-${row.tone}`}>{row.coverage}</span>
            </button>
          ))}
        </div>
      </section>
      <aside className="pdi-dense-inspector">
        <span className="pdi-kicker">SELECTED ACCOUNT</span>
        <strong>{titleFor(props.scenario)}</strong>
        <dl>
          <div><dt>Owner</dt><dd>{props.activeTab.kind === "run" ? "Run Tab" : "File Tab / Session"}</dd></div>
          <div><dt>Identity</dt><dd><code>{props.activeTab.kind === "run" ? props.activeTab.runId : props.activeSpec.revision}</code></dd></div>
          <div><dt>Source reads</dt><dd>0 · retained mock projection</dd></div>
          <div><dt>Authority</dt><dd>Browser Mock only</dd></div>
        </dl>
        <p>{limitFor(props.scenario)}</p>
        <RouteActions {...props} compact />
      </aside>
    </div>
  );
}

function PrototypeEditor({
  variant,
  tabs,
  activeTab,
  route,
  onActivate,
  onClose,
  children,
}: {
  variant: VariantKey;
  tabs: PrototypeTab[];
  activeTab: PrototypeTab;
  route: FileRoute;
  onActivate(tabId: PrototypeTab["id"]): void;
  onClose(tabId: PrototypeTab["id"]): void;
  children: ReactNode;
}) {
  const breadcrumbs = activeTab.kind === "run"
    ? ["Run 01", "Query Scan Account"]
    : breadcrumbFor(FILE_SPECS[activeTab.id], route);
  return (
    <div className="pdi-editor" data-editor-variant={variant}>
      <div className="pane-managed-navigation">
        <div className="pane-tab-bar">
          <div className="pane-local-tabs" role="tablist" aria-label="Prototype File and Run Tabs">
            {tabs.map((tab) => (
              <div
                key={tab.id}
                className={`workbench-tab ${tab.id === activeTab.id ? "is-active" : ""}`}
                role="presentation"
              >
                <button
                  type="button"
                  role="tab"
                  aria-selected={tab.id === activeTab.id}
                  onClick={() => onActivate(tab.id)}
                >
                  <span className="workbench-tab__icon">
                    <WorkbenchIcon name={tab.kind === "run" ? "run" : "paimon"} />
                  </span>
                  <span className="workbench-tab__name">{tab.label}</span>
                </button>
                {tab.id !== HEAD_TAB.id ? (
                  <button
                    type="button"
                    className="workbench-tab__close"
                    aria-label={`Close ${tab.label}`}
                    onClick={() => onClose(tab.id)}
                  >×</button>
                ) : <span />}
              </div>
            ))}
          </div>
          <div className="pane-tab-bar__group-handle" aria-hidden="true" />
        </div>
        <div className="session-navigation">
          <nav className="structural-breadcrumbs" aria-label="Structural Breadcrumb">
            <ol>
              {breadcrumbs.map((crumb, index) => (
                <li key={`${crumb}-${index}`}>
                  <span className={`structural-breadcrumbs__item ${index === 0 ? "is-tone-file" : "is-tone-manifest"}`}>
                    <span className="structural-breadcrumbs__item-icon">
                      <WorkbenchIcon name={index === 0 ? (activeTab.kind === "run" ? "run" : "paimon") : "navigate"} />
                    </span>
                    <span className="structural-breadcrumbs__item-label">{crumb}</span>
                  </span>
                  <span className="structural-breadcrumbs__separator"><WorkbenchIcon name="chevron" /></span>
                </li>
              ))}
            </ol>
          </nav>
        </div>
      </div>
      <div className="pdi-editor__content">{children}</div>
    </div>
  );
}

function PrototypeBanner() {
  return (
    <div className="pdi-mock-banner" role="note">
      <strong>PROTOTYPE · BROWSER MOCK</strong>
      <span>In-memory only · zero native/source operations · illustrative scan and decoder evidence</span>
    </div>
  );
}

const SCENARIOS: ReadonlyArray<{
  key: ScenarioKey;
  short: string;
  label: string;
  icon: Parameters<typeof WorkbenchIcon>[0]["name"];
}> = [
  { key: "current", short: "Current", label: "Current Revision", icon: "snapshot" },
  { key: "history", short: "History", label: "History Inventory", icon: "outline" },
  { key: "change", short: "Change", label: "Revision Change", icon: "duplicate" },
  { key: "layout", short: "Layout", label: "Partition / bucket", icon: "folderOpen" },
  { key: "scan", short: "Scan", label: "Query Scan", icon: "plan" },
  { key: "physical", short: "Physical", label: "Physical Detail", icon: "introspect" },
];

function scenarioTarget(
  scenario: ScenarioKey,
  activeTab: PrototypeTab,
  activeSpec: FileSpec,
  artifact: ArtifactKind,
): string {
  switch (scenario) {
    case "current":
      return activeTab.kind === "file"
        ? activeSpec.sourceName
        : "source partitioned_buckets";
    case "history": return "partitioned_buckets";
    case "change": return "partitioned_buckets · s1 → s3";
    case "layout": return "partitioned_buckets";
    case "scan": return "Run 01 · partitioned_buckets";
    case "physical": return artifactSpec(artifact).sourceName;
  }
}

function artifactSpec(artifact: ArtifactKind): FileSpec {
  return FILE_SPECS[ARTIFACT_TABS[artifact].id];
}

function isArtifactTab(
  tabId: FileTabId,
): tabId is "file-avro" | "file-dv" | "file-hash" {
  return tabId === "file-avro" || tabId === "file-dv" || tabId === "file-hash";
}

function artifactForTab(tabId: "file-avro" | "file-dv" | "file-hash"): ArtifactKind {
  if (tabId === "file-avro") return "avro";
  if (tabId === "file-dv") return "dv";
  return "hash";
}

function artifactLabel(artifact: ArtifactKind): string {
  if (artifact === "avro") return "Avro OCF";
  if (artifact === "dv") return "Deletion vector";
  return "Dynamic HASH";
}

function ScenarioRail({
  active,
  activeTab,
  activeSpec,
  artifact,
  onSelect,
}: {
  active: ScenarioKey;
  activeTab: PrototypeTab;
  activeSpec: FileSpec;
  artifact: ArtifactKind;
  onSelect(scenario: ScenarioKey): void;
}) {
  return (
    <div className="pdi-scenario-rail" role="navigation" aria-label="Global fixture walkthrough">
      <span>Global walkthrough</span>
      {SCENARIOS.map((item, index) => (
        <button
          key={item.key}
          type="button"
          className={active === item.key ? "is-active" : ""}
          aria-current={active === item.key ? "page" : undefined}
          aria-label={`${index + 1} ${item.label} · ${scenarioTarget(item.key, activeTab, activeSpec, artifact)}`}
          onClick={() => onSelect(item.key)}
        >
          <b>{index + 1}</b>
          <span>{item.label}<small>{scenarioTarget(item.key, activeTab, activeSpec, artifact)}</small></span>
        </button>
      ))}
    </div>
  );
}

function RouteHeading(props: VariantProps & { mode: "spine" | "question" | "dense" }) {
  return (
    <header className={`pdi-route-heading is-${props.mode}`}>
      <div>
        <span className="pdi-kicker">{props.activeTab.kind === "run" ? "IMMUTABLE RUN EVIDENCE" : "REVISION-BOUND STRUCTURE"}</span>
        <h1>{titleFor(props.scenario)}</h1>
        <p>{subtitleFor(props.scenario)}</p>
      </div>
      <div className="pdi-heading-badges">
        <span className="pdi-status is-mock">MOCK</span>
        <span className="pdi-status is-complete">complete envelope</span>
        <code>{props.activeTab.kind === "run" ? props.activeTab.runId : props.activeSpec.revision}</code>
      </div>
    </header>
  );
}

function RouteEvidence(props: VariantProps & { presentation: "spine" | "canvas" }) {
  switch (props.scenario) {
    case "current": return <CurrentRevisionEvidence {...props} />;
    case "history": return <HistoryEvidence {...props} />;
    case "change": return <RevisionChangeEvidence {...props} />;
    case "layout": return <LayoutEvidence {...props} />;
    case "scan": return <ScanEvidence {...props} />;
    case "physical": return <PhysicalEvidence {...props} />;
  }
}

function CurrentRevisionEvidence(props: VariantProps) {
  const historical = props.activeSpec.tab.id === HISTORY_TAB.id;
  return (
    <div className="pdi-evidence-stack">
      <div className="pdi-metric-grid">
        <Metric label="Bound Snapshot" value={`#${props.activeSpec.snapshotId}`} note="selected root" tone="snapshot" />
        <Metric label="Exact Schema" value={`#${props.activeSpec.schemaId}`} note="referenced by Snapshot" tone="schema" />
        <Metric label="Active identities" value={historical ? "3 mock" : "7"} note="Manifest-derived" tone="data" />
        <Metric label="Query gate" value="Enabled" note="provider inventory agrees" tone="positive" />
      </div>
      <section className="pdi-account-panel">
        <PanelTitle icon="evidence" title="Current Revision Account" subtitle="Sections remain distinct even when shown together" />
        <div className="pdi-account-sections">
          <AccountSection title="Revision roots" status="complete" detail={`${props.activeSpec.revision} · immutable for this Session`} />
          <AccountSection title="Manifest ledger" status="complete" detail="Occurrence → shared Artifact → Entry occurrence → Data identity" />
          <AccountSection title="Active-file account" status="complete" detail={historical ? "Snapshot 1 membership, independent from head" : "7 unique active Parquet identities; membership is not drill-in capability"} />
          <AccountSection title="Layout account" status="complete" detail={historical ? "Historical physical layout retained" : "east/west · buckets 0/1 · 15 physical records"} />
          <AccountSection title="Provider cross-check" status="agrees" detail="Query-readable inventory is an independent check, not the membership authority" />
        </div>
      </section>
      <RouteActions {...props} />
    </div>
  );
}

function HistoryEvidence(props: VariantProps) {
  const opened = props.state.tabs.some((tab) => tab.id === HISTORY_TAB.id);
  return (
    <div className="pdi-evidence-stack">
      <section className="pdi-account-panel">
        <PanelTitle icon="snapshot" title="Paimon History Inventory" subtitle="Open-retained selection evidence · zero source I/O on this route" />
        <div className="pdi-history-summary">
          <div><span>Inventory identity</span><code>history.mock.partitioned.3</code></div>
          <div><span>Selected branch</span><strong>main</strong></div>
          <div><span>Observed head</span><strong>Snapshot 3</strong></div>
          <div><span>Coverage</span><strong className="pdi-positive">complete 1…3</strong></div>
        </div>
        <div className="pdi-history-table" role="table" aria-label="Mock retained Snapshot history">
          <div role="row" className="pdi-history-row is-header">
            <span>Snapshot</span><span>Schema</span><span>Commit kind</span><span>Selection</span>
          </div>
          {[3, 2, 1].map((snapshot) => (
            <div role="row" className={snapshot === 3 ? "pdi-history-row is-current" : "pdi-history-row"} key={snapshot}>
              <strong>#{snapshot}</strong>
              <code>schema-0</code>
              <span>APPEND</span>
              {snapshot === 3 ? (
                <span className="pdi-status is-complete">bound Session</span>
              ) : snapshot === 1 ? (
                <button type="button" onClick={() => props.onOpenHistorical("current")}>
                  {opened ? "Focus Session" : "Open as new Session"}
                </button>
              ) : (
                <button type="button" disabled title="Only Snapshot 1 is wired in this compact walkthrough">Retained selector</button>
              )}
            </div>
          ))}
        </div>
      </section>
      <div className="pdi-callout is-info">
        <WorkbenchIcon name="duplicate" />
        <div><strong>Selection never rebinds this File Tab.</strong><span>Snapshot 1 opens a complete, independent Session and mints new opaque references.</span></div>
      </div>
      <RouteActions {...props} />
    </div>
  );
}

function RevisionChangeEvidence(props: VariantProps) {
  return (
    <div className="pdi-evidence-stack">
      <div className="pdi-revision-pair">
        <RevisionCard role="BASELINE" snapshot={1} files="3 mock" rows="physical mock" />
        <div className="pdi-revision-link"><WorkbenchIcon name="arrow" /><span>ordered on main</span></div>
        <RevisionCard role="SUBJECT" snapshot={3} files="7" rows="15 physical" />
      </div>
      <section className="pdi-account-panel">
        <PanelTitle icon="duplicate" title="Revision Change Account" subtitle="Pure derivation over two independently admitted Current Revision Accounts" />
        <div className="pdi-change-grid">
          <ChangeRow area="Schema" claim="Unchanged · Schema 0" basis="stable field IDs" />
          <ChangeRow area="Membership" claim="Added and removed identity sets" basis="full Paimon Data File Identity" />
          <ChangeRow area="Layout" claim="east/west and buckets 0/1 at subject" basis="compatible Partition Identity + Bucket Coordinate" />
          <ChangeRow area="Compaction" claim="No input/output lineage claimed" basis="commit kind + membership changes only" tone="limit" />
        </div>
      </section>
      <div className="pdi-callout is-warning"><WorkbenchIcon name="error" /><div><strong>Not general Comparison</strong><span>Closing either Session removes this derived relationship; side-by-side Tabs alone prove nothing.</span></div></div>
      <RouteActions {...props} />
    </div>
  );
}

function LayoutEvidence(props: VariantProps) {
  const partitions = [
    { id: "east" as const, files: 4, rows: 8, bytes: "mock 14.2 KiB" },
    { id: "west" as const, files: 3, rows: 7, bytes: "mock 10.3 KiB" },
  ];
  return (
    <div className="pdi-layout-account">
      <div className="pdi-partition-list" role="listbox" aria-label="Partition identities">
        <span className="pdi-kicker">PARTITION IDENTITIES</span>
        {partitions.map((partition) => (
          <button
            key={partition.id}
            type="button"
            role="option"
            aria-selected={props.state.selectedPartition === partition.id}
            className={props.state.selectedPartition === partition.id ? "is-active" : ""}
            onClick={() => props.onPartition(partition.id)}
          >
            <span><WorkbenchIcon name="folderOpen" /><strong>region = {partition.id}</strong></span>
            <small>{partition.files} files · {partition.rows} physical records</small>
          </button>
        ))}
      </div>
      <section className="pdi-account-panel">
        <PanelTitle icon="dataFile" title={`region = ${props.state.selectedPartition}`} subtitle="Typed value derived from raw BinaryRow + Schema 0" />
        <div className="pdi-bucket-grid">
          {[0, 1].map((bucket) => (
            <button
              key={bucket}
              type="button"
              className={props.state.selectedBucket === bucket ? "is-active" : ""}
              onClick={() => props.onBucket(bucket as 0 | 1)}
            >
              <span>Bucket {bucket}</span>
              <strong>{bucket === 0 ? "2 active files" : "2 active files"}</strong>
              <small>fixed mode · file totalBuckets 2</small>
            </button>
          ))}
        </div>
        <div className="pdi-file-ledger">
          <div><code>data-evidence-{props.state.selectedPartition}-{props.state.selectedBucket}-a.parquet</code><span>L0</span><span>active</span></div>
          <div><code>data-evidence-{props.state.selectedPartition}-{props.state.selectedBucket}-b.parquet</code><span>L0</span><span>active</span></div>
        </div>
        <p className="pdi-panel-note">Preview owns the bounded <strong>Physical File Rows</strong>. This Editor account owns identity and layout evidence, not logical table rows.</p>
      </section>
    </div>
  );
}

function ScanEvidence(props: VariantProps) {
  return (
    <div className="pdi-evidence-stack">
      <div className="pdi-callout is-warning">
        <WorkbenchIcon name="error" />
        <div><strong>Illustrative planner account</strong><span>The typed same-pass observation seam is not implemented. Counts below are deliberate mock values, never current product evidence.</span></div>
      </div>
      <section className="pdi-account-panel">
        <PanelTitle icon="query" title="Pushed Scan Input" subtitle="Captured from this provider invocation, not reconstructed from SQL" />
        <div className="pdi-scan-input">
          <code>SELECT region, id, payload FROM data WHERE region = 'east' AND id = 2</code>
          <div><span>Projection</span><strong>field IDs 0, 1, 2</strong></div>
          <div><span>Translated predicate</span><strong>AND(eq(field#0,"east"), eq(field#1,2))</strong></div>
          <div><span>Residual</span><strong>none · MOCK</strong></div>
        </div>
      </section>
      <section className="pdi-account-panel">
        <PanelTitle icon="plan" title="Metadata Planning Funnel" subtitle="Applicability, producer reporting, and collection coverage stay orthogonal" />
        <div className="pdi-funnel">
          <FunnelStage label="Manifest candidates" before="3 mock" after="2 mock" state="applied · reported" />
          <FunnelStage label="Partition identities" before="2" after="1 mock" state="applied · reported" />
          <FunnelStage label="Bucket coordinates" before="2" after="1 mock" state="applied · reported" />
          <FunnelStage label="Planned splits" before="—" after="1 mock" state="complete · illustrative" />
        </div>
      </section>
      <div className="pdi-plane-strip">
        <Plane label="Planned file" value="identity-ref.mock.east.b0" status="reported" />
        <Plane label="Observed read" value="no value" status="notReported" />
        <Plane label="Runtime index use" value="no value" status="notReported" />
      </div>
      <RouteActions {...props} />
    </div>
  );
}

function PhysicalEvidence(props: VariantProps) {
  return (
    <div className="pdi-evidence-stack">
      <div className="pdi-artifact-tabs" role="tablist" aria-label="Physical artifact families">
        {(["avro", "dv", "hash"] as const).map((artifact) => (
          <button
            key={artifact}
            type="button"
            role="tab"
            aria-selected={props.state.artifact === artifact}
            className={props.state.artifact === artifact ? "is-active" : ""}
            onClick={() => props.onArtifact(artifact)}
          >
            <WorkbenchIcon name={artifact === "avro" ? "dataFile" : artifact === "dv" ? "introspect" : "range"} />
            {artifact === "avro" ? "Avro OCF" : artifact === "dv" ? "Deletion vector" : "Dynamic HASH"}
          </button>
        ))}
      </div>
      {props.state.artifact === "avro" && <AvroDetail />}
      {props.state.artifact === "dv" && <DeletionVectorDetail />}
      {props.state.artifact === "hash" && <HashDetail />}
    </div>
  );
}

function AvroDetail() {
  return (
    <div className="pdi-physical-grid">
      <section className="pdi-account-panel">
        <PanelTitle icon="dataFile" title="Avro container structure" subtitle="File Tab: avro_append · retained structure mock" />
        <div className="pdi-definition-grid">
          <Definition term="Capability basis" value="prisenaOwnedPinnedFormat · proposed" />
          <Definition term="Magic / codec" value="Obj\u0001 / snappy · illustrative" />
          <Definition term="Writer Schema" value="record{id:int,payload:string}" />
          <Definition term="Block inventory" value="complete mock · 2 blocks" />
        </div>
        <div className="pdi-block-list">
          <div><b>Block 0</b><span>2 declared records</span><code>stored 47 B · MOCK</code></div>
          <div><b>Block 1</b><span>2 declared records</span><code>stored 51 B · MOCK</code></div>
        </div>
      </section>
      <section className="pdi-account-panel pdi-live-detail">
        <PanelTitle icon="introspect" title="Block 0 · Live Detail" subtitle="Explicit, replaceable, bounded source-read shape" />
        <span className="pdi-status is-mock">MOCK RESULT</span>
        <pre>4f 62 6a 01 04 14 61 76 72 6f 2e 63 6f 64 65 63</pre>
        <p>Stored sample: 16 / 64 bytes · descriptive offsets only · no arbitrary range authority.</p>
        <p className="pdi-panel-note">Bounded decoded records belong to <strong>Physical File Rows</strong> in Preview, never table Query Results.</p>
      </section>
    </div>
  );
}

function DeletionVectorDetail() {
  return (
    <div className="pdi-physical-grid">
      <section className="pdi-account-panel">
        <PanelTitle icon="introspect" title="Deletion Vector Declaration" subtitle="pk_dv · Snapshot 4 · Index Manifest evidence" />
        <div className="pdi-definition-grid">
          <Definition term="Associated identity" value="data-b628…parquet · exact reference" />
          <Definition term="Declared range" value="offset 1 · length 22" />
          <Definition term="Declared cardinality" value="1 physical position" />
          <Definition term="Index file" value="31 bytes · retained witness" />
        </div>
      </section>
      <section className="pdi-account-panel pdi-live-detail">
        <PanelTitle icon="range" title="DV payload detail" subtitle="Proposed typed Live Source Read · no row Preview" />
        <span className="pdi-status is-mock">ILLUSTRATIVE DECODE</span>
        <div className="pdi-position-list"><span>#0</span><strong>physical row position 2</strong><small>MOCK · not a primary key or logical deleted row</small></div>
        <div className="pdi-agreement"><span>Declared ↔ decoded cardinality</span><strong>1 = 1 · illustrative</strong></div>
        <p>Checksum status: <strong>not verified by the current pinned reader</strong>. Production must not upgrade this claim without its own decoder.</p>
      </section>
    </div>
  );
}

function HashDetail() {
  return (
    <div className="pdi-physical-grid">
      <section className="pdi-account-panel">
        <PanelTitle icon="range" title="Dynamic HASH shard" subtitle="dynamic_pk · bucket 3 · Index Manifest evidence" />
        <div className="pdi-definition-grid">
          <Definition term="Bucket mode" value="dynamic primary-key · bucket=-1" />
          <Definition term="Actual buckets" value="0, 1, 2, 3" />
          <Definition term="Shard coverage" value="bucket 3 · 2 declared rows" />
          <Definition term="Capability basis" value="prisenaOwnedPinnedFormat · proposed" />
        </div>
      </section>
      <section className="pdi-account-panel pdi-live-detail">
        <PanelTitle icon="introspect" title="HASH payload values" subtitle="Signed big-endian i32 · bounded ordered page" />
        <span className="pdi-status is-mock">MOCK RESULT</span>
        <div className="pdi-hash-values"><code>-183742914</code><code>614903275</code></div>
        <p>Hashes are not keys, universal bucket mappings, or proof that the Query Scan consulted this shard.</p>
      </section>
    </div>
  );
}

function RouteActions(props: VariantProps & { compact?: boolean }) {
  const fileTabId = props.activeTab.kind === "file" ? props.activeTab.id : null;
  if (props.scenario === "history") {
    return <button className="pdi-primary-action" type="button" onClick={() => props.onOpenHistorical("current")}><WorkbenchIcon name="duplicate" />Open Snapshot 1 as a new Session</button>;
  }
  if (props.scenario === "current") {
    if (fileTabId === HISTORY_TAB.id) {
      return <div className="pdi-action-row"><button type="button" onClick={() => props.onFileRoute(fileTabId, "change")}>View ordered Revision Change</button><button type="button" onClick={() => props.onFileRoute(HEAD_TAB.id, "current")}>Focus partitioned_buckets head Session</button></div>;
    }
    if (fileTabId !== null && isArtifactTab(fileTabId)) {
      return <button className="pdi-primary-action" type="button" onClick={() => props.onFileRoute(fileTabId, "physical")}><WorkbenchIcon name="introspect" />Return to {props.activeSpec.sourceName} Physical Detail</button>;
    }
    return <div className="pdi-action-row"><button type="button" onClick={() => props.onWalkthrough("history")}>Browse partitioned_buckets History</button><button type="button" onClick={() => props.onWalkthrough("layout")}>Explore partitioned_buckets layout</button></div>;
  }
  if (props.scenario === "change") {
    return <div className="pdi-action-row"><button type="button" onClick={() => props.onFileRoute(HISTORY_TAB.id, "current")}>Focus Snapshot 1 Current Account</button><button type="button" onClick={() => props.onWalkthrough("history")}>Open partitioned_buckets History Inventory</button></div>;
  }
  if (props.scenario === "layout") {
    return <button className="pdi-primary-action" type="button" onClick={() => props.onWalkthrough("scan")}><WorkbenchIcon name="run" />Open immutable pruned Run</button>;
  }
  if (props.scenario === "scan") {
    return <button className="pdi-primary-action" type="button" onClick={() => props.onFileRoute(HEAD_TAB.id, "current")}><WorkbenchIcon name="snapshot" />Reveal bound partitioned_buckets Current Revision</button>;
  }
  if (props.compact) return null;
  return <div className="pdi-action-row"><button type="button" onClick={() => props.onArtifact("avro")}>Open avro_append</button><button type="button" onClick={() => props.onArtifact("dv")}>Open pk_dv Snapshot 4</button><button type="button" onClick={() => props.onArtifact("hash")}>Open dynamic_pk</button></div>;
}

function PrototypeExplorer({
  activeSpec,
  onOpenCurrent,
  onArtifact,
}: {
  activeSpec: FileSpec;
  onOpenCurrent(): void;
  onArtifact(artifact: ArtifactKind): void;
}) {
  return (
    <div className="pdi-tool pdi-explorer">
      <div className="pdi-tool-banner">PROTOTYPE FIXTURES · MOCK</div>
      <div className="pdi-tree-row is-folder"><WorkbenchIcon name="folderOpen" /><strong>paimon</strong></div>
      <button type="button" className={activeSpec.sourceName === "partitioned_buckets" ? "is-active" : ""} onClick={onOpenCurrent}><WorkbenchIcon name="paimon" /><span>partitioned_buckets</span><small>s3</small></button>
      <button type="button" className={activeSpec.sourceName === "avro_append" ? "is-active" : ""} onClick={() => onArtifact("avro")}><WorkbenchIcon name="paimon" /><span>avro_append</span><small>s2</small></button>
      <button type="button" className={activeSpec.sourceName === "pk_dv" ? "is-active" : ""} onClick={() => onArtifact("dv")}><WorkbenchIcon name="paimon" /><span>pk_dv · history</span><small>s4</small></button>
      <button type="button" className={activeSpec.sourceName === "dynamic_pk" ? "is-active" : ""} onClick={() => onArtifact("hash")}><WorkbenchIcon name="paimon" /><span>dynamic_pk</span><small>s1</small></button>
      <p>Opening a fixture creates or focuses an independent mock File Tab. It never rebinds the active Session.</p>
    </div>
  );
}

function PrototypeOutline({
  activeTab,
  route,
  onRunScan,
  onFileRoute,
}: {
  activeTab: PrototypeTab;
  route: FileRoute;
  onRunScan(): void;
  onFileRoute(tabId: FileTabId, route: FileRoute): void;
}) {
  if (activeTab.kind === "run") {
    return (
      <div className="pdi-tool pdi-outline" role="tree" aria-label="Run Tab Outline">
        <OutlineRoot label="Run 01 · immutable" icon="run" />
        <OutlineLeaf label="Summary" />
        <OutlineLeaf label="Plans" />
        <OutlineLeaf label="Query Scan Account" active onClick={onRunScan} />
        <OutlineLeaf label="Results" />
        <OutlineLeaf label="Arrow" />
      </div>
    );
  }
  return (
    <div className="pdi-tool pdi-outline" role="tree" aria-label="File Tab Outline">
      <OutlineRoot label={FILE_SPECS[activeTab.id].sourceName} icon="paimon" />
      <OutlineLeaf label="Current Revision Account" active={route === "current"} onClick={() => onFileRoute(activeTab.id, "current")} />
      {activeTab.id === HEAD_TAB.id && <OutlineLeaf label="History Inventory" active={route === "history"} onClick={() => onFileRoute(activeTab.id, "history")} />}
      {activeTab.id === HISTORY_TAB.id && <OutlineLeaf label="Revision Change Account" active={route === "change"} onClick={() => onFileRoute(activeTab.id, "change")} />}
      {activeTab.id === HEAD_TAB.id && <OutlineLeaf label="Partitions & buckets" active={route === "layout"} onClick={() => onFileRoute(activeTab.id, "layout")} />}
      {isArtifactTab(activeTab.id) && (
        <OutlineBranch label="Physical artifacts" active={route === "physical"}>
          <OutlineLeaf label={artifactLabel(artifactForTab(activeTab.id))} active={route === "physical"} onClick={() => onFileRoute(activeTab.id, "physical")} />
        </OutlineBranch>
      )}
      <OutlineLeaf label="Query" />
    </div>
  );
}

function PrototypeEvidence({
  activeTab,
  spec,
  route,
}: {
  activeTab: PrototypeTab;
  spec: FileSpec;
  route: FileRoute;
}) {
  return (
    <div className="pdi-tool pdi-evidence-tool">
      <div className="pdi-tool-banner">READ-ONLY ACTIVE CONTEXT · MOCK</div>
      <dl>
        <div><dt>Tab owner</dt><dd>{activeTab.kind === "file" ? "File Tab" : "Run Tab"}</dd></div>
        <div><dt>Session</dt><dd><code>{activeTab.sessionId}</code></dd></div>
        <div><dt>Target Revision</dt><dd><code>{spec.revision}</code></dd></div>
        <div><dt>Route</dt><dd>{activeTab.kind === "file" ? route : "query-scan"}</dd></div>
        <div><dt>Structure reads</dt><dd>0 · retained projection</dd></div>
        <div><dt>Origin</dt><dd><span className="pdi-status is-mock">browserMock</span></dd></div>
      </dl>
      <p>{spec.purpose}</p>
    </div>
  );
}

function PrototypePreview({
  spec,
  route,
  artifact,
}: {
  spec: FileSpec;
  route: FileRoute;
  artifact: ArtifactKind;
}) {
  const avro = spec.tab.id === "file-avro" && artifact === "avro";
  const layout = spec.tab.id === "file-head" && route === "layout";
  if (!avro && !layout) {
    return <ToolEmpty title="No Preview requested" detail="Preview is one replaceable File-Tab-owned slot. DV positions and HASH values are not Physical File Rows." />;
  }
  const rows = avro
    ? [["0", "+I", "1", "a"], ["0", "+I", "2", "b"], ["1", "+I", "3", "c"]]
    : [["0", "+I", "east", "2", "e2-old"], ["0", "+U", "east", "2", "e2-new"]];
  return (
    <div className="pdi-tool pdi-preview-tool">
      <div className="pdi-preview-context">
        <span className="pdi-kicker">PHYSICAL FILE ROWS · MOCK</span>
        <strong>{avro ? "avro_append / data child" : "partitioned_buckets / east / bucket 0"}</strong>
        <small>Before Paimon merge, DV masking, or Schema evolution mapping</small>
      </div>
      <div className="pdi-preview-table" role="table" aria-label="Mock Physical File Rows">
        {rows.map((row, index) => <div role="row" key={index}>{row.map((cell, cellIndex) => <code role="cell" key={cellIndex}>{cell}</code>)}</div>)}
      </div>
    </div>
  );
}

function PrototypeRunResult() {
  return (
    <div className="pdi-tool pdi-run-result">
      <div className="pdi-preview-context">
        <span className="pdi-kicker">RUN RESULT · IMMUTABLE MOCK</span>
        <strong>run-mock-east-id-2</strong>
        <small>Exactly one retained logical row · never a File Preview fallback</small>
      </div>
      <div className="pdi-preview-table" role="table" aria-label="Mock immutable Run Result">
        <div role="row"><strong role="columnheader">region</strong><strong role="columnheader">id</strong><strong role="columnheader">payload</strong></div>
        <div role="row"><code role="cell">east</code><code role="cell">2</code><code role="cell">e2-new</code></div>
      </div>
    </div>
  );
}

function PrototypeActivity({ explorerVisible, onToggle }: { explorerVisible: boolean; onToggle(): void }) {
  return (
    <nav className="activity-bar pdi-activity" aria-label="Prototype Activity Bar">
      <div className="activity-bar__views">
        <button type="button" className={`activity-bar__item ${explorerVisible ? "is-active" : ""}`} aria-label="Toggle Explorer" aria-pressed={explorerVisible} onClick={onToggle}><WorkbenchIcon name="explorer" /></button>
      </div>
      <span title="Browser Mock only">M</span>
    </nav>
  );
}

function QuestionCard({ active, icon, title, detail, action, onClick }: { active: boolean; icon: Parameters<typeof WorkbenchIcon>[0]["name"]; title: string; detail: string; action: string; onClick(): void }) {
  return <li><button type="button" className={active ? "is-active" : ""} onClick={onClick}><WorkbenchIcon name={icon} /><strong>{title}</strong><span>{detail}</span><i>{action} →</i></button></li>;
}

function Metric({ label, value, note, tone }: { label: string; value: string; note: string; tone: string }) {
  return <article className={`pdi-metric is-${tone}`}><span>{label}</span><strong>{value}</strong><small>{note}</small></article>;
}

function PanelTitle({ icon, title, subtitle }: { icon: Parameters<typeof WorkbenchIcon>[0]["name"]; title: string; subtitle: string }) {
  return <header className="pdi-panel-title"><WorkbenchIcon name={icon} /><div><strong>{title}</strong><span>{subtitle}</span></div><span className="pdi-status is-mock">MOCK</span></header>;
}

function AccountSection({ title, status, detail }: { title: string; status: string; detail: string }) {
  return <div className="pdi-account-section"><span className="pdi-status is-complete">{status}</span><strong>{title}</strong><p>{detail}</p><button type="button" aria-label={`Open ${title}`}>→</button></div>;
}

function RevisionCard({ role, snapshot, files, rows }: { role: string; snapshot: number; files: string; rows: string }) {
  return <article className="pdi-revision-card"><span>{role}</span><strong>Snapshot {snapshot}</strong><code>main@snapshot-{snapshot}·schema-0</code><small>{files} identities · {rows}</small></article>;
}

function ChangeRow({ area, claim, basis, tone = "normal" }: { area: string; claim: string; basis: string; tone?: "normal" | "limit" }) {
  return <div className={tone === "limit" ? "is-limit" : ""}><strong>{area}</strong><span>{claim}</span><small>{basis}</small></div>;
}

function FunnelStage({ label, before, after, state }: { label: string; before: string; after: string; state: string }) {
  return <div className="pdi-funnel-stage"><span>{label}</span><code>{before}</code><WorkbenchIcon name="arrow" /><strong>{after}</strong><small>{state}</small></div>;
}

function Plane({ label, value, status }: { label: string; value: string; status: string }) {
  return <div><span>{label}</span><code>{value}</code><small>{status}</small></div>;
}

function Definition({ term, value }: { term: string; value: string }) {
  return <div><dt>{term}</dt><dd>{value}</dd></div>;
}

function OutlineRoot({ label, icon }: { label: string; icon: Parameters<typeof WorkbenchIcon>[0]["name"] }) {
  return <div className="pdi-outline-root" role="treeitem" aria-expanded="true"><WorkbenchIcon name="chevronDown" /><WorkbenchIcon name={icon} /><strong>{label}</strong></div>;
}

function OutlineLeaf({ label, active = false, onClick }: { label: string; active?: boolean; onClick?(): void }) {
  return <button type="button" role="treeitem" className={`pdi-outline-leaf ${active ? "is-active" : ""}`} onClick={onClick}><WorkbenchIcon name="navigate" /><span>{label}</span></button>;
}

function OutlineBranch({ label, active, children }: { label: string; active: boolean; children: ReactNode }) {
  return <div className={`pdi-outline-branch ${active ? "is-active" : ""}`} role="group"><div><WorkbenchIcon name="chevronDown" /><strong>{label}</strong></div><div>{children}</div></div>;
}

function ToolEmpty({ title, detail }: { title: string; detail: string }) {
  return <div className="pdi-tool-empty"><WorkbenchIcon name="preview" /><strong>{title}</strong><p>{detail}</p></div>;
}

function denseRowsFor(props: VariantProps): Array<{ term: string; value: string; provenance: string; coverage: string; tone: "complete" | "mock" | "limit" }> {
  switch (props.scenario) {
    case "current": return [
      { term: "Target Revision", value: props.activeSpec.revision, provenance: "Snapshot + Schema roots", coverage: "complete", tone: "complete" },
      { term: "Active identities", value: props.activeSpec.tab.id === HISTORY_TAB.id ? "3 mock" : "7", provenance: "Manifest-derived", coverage: "complete", tone: "complete" },
      { term: "Provider inventory", value: "agrees", provenance: "pinned provider", coverage: "complete", tone: "complete" },
      { term: "Logical row count", value: "not in this account", provenance: "causal limit", coverage: "n/a", tone: "limit" },
    ];
    case "history": return [
      { term: "Inventory identity", value: "history.mock.partitioned.3", provenance: "Open retained", coverage: "complete", tone: "complete" },
      { term: "Snapshot roots", value: "1, 2, 3", provenance: "selected main branch", coverage: "complete", tone: "complete" },
      { term: "Schema roots", value: "0", provenance: "fixed upper bound", coverage: "complete", tone: "complete" },
      { term: "Historical graphs", value: "not retained here", provenance: "new Session on selection", coverage: "n/a", tone: "limit" },
    ];
    case "change": return [
      { term: "Relationship", value: "Snapshot 1 → 3", provenance: "ordered same branch", coverage: "complete", tone: "complete" },
      { term: "Schema", value: "unchanged Schema 0", provenance: "stable field IDs", coverage: "complete", tone: "complete" },
      { term: "Membership", value: "identity set difference", provenance: "full native keys", coverage: "complete mock", tone: "mock" },
      { term: "Compaction lineage", value: "not claimed", provenance: "causal limit", coverage: "n/a", tone: "limit" },
    ];
    case "layout": return [
      { term: "Partition", value: `region=${props.state.selectedPartition}`, provenance: "BinaryRow + Schema 0", coverage: "complete", tone: "complete" },
      { term: "Bucket", value: `${props.state.selectedBucket} / total 2`, provenance: "file-written coordinate", coverage: "complete", tone: "complete" },
      { term: "Physical records", value: "15 at head", provenance: "unique active identities", coverage: "complete", tone: "complete" },
      { term: "Logical rows", value: "12 via Query", provenance: "separate provider oracle", coverage: "separate", tone: "limit" },
    ];
    case "scan": return [
      { term: "Pushed predicate", value: "region=east AND id=2", provenance: "same-pass provider", coverage: "illustrative", tone: "mock" },
      { term: "Planned split", value: "split-ref.mock.1", provenance: "metadata planning", coverage: "illustrative", tone: "mock" },
      { term: "Observed read", value: "no value", provenance: "reader observer", coverage: "notReported", tone: "limit" },
      { term: "Run result", value: "east, 2, e2-new", provenance: "immutable Run", coverage: "complete mock", tone: "mock" },
    ];
    case "physical": return [
      { term: "Artifact family", value: props.state.artifact, provenance: "Paimon semantic graph", coverage: "complete mock", tone: "mock" },
      { term: "Capability", value: "proposed", provenance: "ADR-0062 matrix", coverage: "not implemented", tone: "limit" },
      { term: "Detail lifecycle", value: "explicit bounded Live read", provenance: "typed reference", coverage: "illustrative", tone: "mock" },
      { term: "Generic byte read", value: "forbidden", provenance: "authority boundary", coverage: "complete", tone: "complete" },
    ];
  }
}

function spineFor(scenario: ScenarioKey): Array<{ title: string; detail: string }> {
  switch (scenario) {
    case "current": return [
      { title: "Bind one Revision", detail: "Snapshot + exact Schema inside one Session" },
      { title: "Replay retained ledgers", detail: "Occurrence, Artifact, Entry, and identity stay distinct" },
      { title: "Explain admitted state", detail: "Membership and provider readability are separate" },
    ];
    case "history": return [
      { title: "Freeze the inventory", detail: "One Open-retained complete-or-terminal generation" },
      { title: "Choose an opaque selector", detail: "No path, tag text, or lazy source read crosses UI" },
      { title: "Open a new Session", detail: "Historical Revision gets a complete independent account" },
    ];
    case "change": return [
      { title: "Admit both endpoints", detail: "Each has its own Current Revision Account" },
      { title: "Prove branch order", detail: "One retained Inventory relates Snapshot 1 and 3" },
      { title: "Derive differences", detail: "Stable field IDs and exact native comparison keys only" },
    ];
    case "layout": return [
      { title: "Decode partition identity", detail: "Raw BinaryRow remains authority" },
      { title: "Bind bucket coordinate", detail: "Mode + partition + ID + file-written total" },
      { title: "Project physical account", detail: "File/record aggregates count unique active identities" },
    ];
    case "scan": return [
      { title: "Freeze Run input", detail: "One immutable Run and exact Target Binding" },
      { title: "Capture same-pass planning", detail: "Pushed inputs, trace, splits, and identity links" },
      { title: "Separate observations", detail: "Planned, opened, and runtime-pruned never collapse" },
    ];
    case "physical": return [
      { title: "Identify artifact role", detail: "Paimon owns semantic ancestry" },
      { title: "Resolve family capability", detail: "Avro, DV, and HASH keep distinct contracts" },
      { title: "Admit explicit Live detail", detail: "Typed reference + fixed bounds + post-validation" },
    ];
  }
}

function limitFor(scenario: ScenarioKey): string {
  switch (scenario) {
    case "current": return "Physical records are not logical table rows; retained state is not wall-clock latest.";
    case "history": return "Inventory rows are selectors, not lightweight Current Revision Accounts.";
    case "change": return "No logical row history, causal compaction lineage, or general Comparison is inferred.";
    case "layout": return "Bucket ID is not bucket count, task parallelism, or logical partition identity.";
    case "scan": return "Planned files are not observed reads; index presence is not index use.";
    case "physical": return "No generic byte reader, standalone child Query, or table-row claim is admitted.";
  }
}

function titleFor(scenario: ScenarioKey): string {
  return SCENARIOS.find((item) => item.key === scenario)?.label ?? scenario;
}

function subtitleFor(scenario: ScenarioKey): string {
  switch (scenario) {
    case "current": return "What the bound Revision contains and why its artifacts are admitted.";
    case "history": return "Which retained branch/Snapshot/Schema roots may start another immutable Open.";
    case "change": return "What changed between two proven same-branch, independently admitted Revisions.";
    case "layout": return "How partition identities, bucket coordinates, files, and physical records relate.";
    case "scan": return "Why this exact successful Run planned a bounded subset—and what it did not observe.";
    case "physical": return "What a selected format-native artifact contains under its own bounded capability.";
  }
}

function breadcrumbFor(spec: FileSpec, route: FileRoute): string[] {
  if (route === "current") return [spec.sourceName, "Current Revision"];
  if (route === "history") return [spec.sourceName, "History"];
  if (route === "change") return [spec.sourceName, "Revision Change"];
  if (route === "layout") return [spec.sourceName, "Current Revision", "Partitions & buckets"];
  return [spec.sourceName, "Physical artifacts", spec.tab.id === "file-avro" ? "Avro OCF" : spec.tab.id === "file-dv" ? "Deletion vector" : "Dynamic HASH"];
}

function projectLayoutOrMinimum(
  state: WorkbenchLayoutState,
  viewport: { width: number; height: number },
  available: readonly WorkbenchViewId[],
): WorkbenchLayoutProjection {
  const outcome = projectWorkbenchLayout(state, viewport, available);
  if (outcome.ok) return outcome.projection;
  const fallback = projectWorkbenchLayout(state, { width: 576, height: 422 }, available);
  if (fallback.ok) return fallback.projection;
  throw new Error(fallback.error.message);
}

function readVariant(): VariantKey {
  const value = new URLSearchParams(window.location.search).get("variant")?.toUpperCase();
  return value === "B" || value === "C" ? value : "A";
}

function assertNever(value: never): never {
  throw new Error(`Unexpected prototype value: ${String(value)}`);
}
