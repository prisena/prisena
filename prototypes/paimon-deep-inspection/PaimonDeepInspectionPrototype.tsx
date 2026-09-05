// Three navigation variants for Paimon Deep Inspection, switchable through
// ?variant=A|B|C inside Prisena's existing Workbench host.
// PROTOTYPE ONLY: in-memory Browser Mock evidence, no native bridge or mutation.

import {
  Fragment,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { mockPaimonOverview } from "../../src/mockData";
import { useTheme } from "../../src/theme";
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
import type { PrototypeVariant } from "../PrototypeSwitcher";
import { PrototypeHarness, useSurfaceTone } from "../harness/PrototypeHarness";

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
  /** Unique active Parquet identities admitted by this Session's Manifest ledger. */
  activeIdentities: string;
  /** Independent query-readable cross-check outcome for this exact Revision. */
  providerInventory: "agrees" | "disagrees";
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

// The walkthrough fixture is deliberately a table worth arguing about: 214
// committed Snapshots, an Open-retained inventory generation bounded at 200 (so
// the branch tail is *not* retained), 186 active identities at head, and a
// historical Session whose provider cross-check disagrees. Nothing here is
// complete-by-construction; each variant has to say so before drill-in.
const HEAD_SNAPSHOT = 214;
const RETAINED_SNAPSHOTS = 200;
const OLDEST_RETAINED_SNAPSHOT = HEAD_SNAPSHOT - RETAINED_SNAPSHOTS + 1;
const HEAD_IDENTITIES = "186";
const HISTORICAL_IDENTITIES = "44 mock";
const HISTORICAL_PROVIDER_IDENTITIES = "41 mock";
const HEAD_RECORDS = "4.28 M";

const HEAD_TAB: FileTab = {
  id: "file-head",
  kind: "file",
  label: "partitioned_buckets",
  sessionId: "session-partitioned-head",
};

const HISTORY_TAB: FileTab = {
  id: "file-history",
  kind: "file",
  label: `partitioned_buckets · s${OLDEST_RETAINED_SNAPSHOT}`,
  sessionId: `session-partitioned-s${OLDEST_RETAINED_SNAPSHOT}`,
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
    snapshotId: HEAD_SNAPSHOT,
    schemaId: 0,
    revision: `main@snapshot-${HEAD_SNAPSHOT}·schema-0`,
    purpose: "Current Revision Account and partition/bucket diagnosis",
    activeIdentities: HEAD_IDENTITIES,
    providerInventory: "agrees",
  },
  "file-history": {
    tab: HISTORY_TAB,
    sourceName: "partitioned_buckets",
    branch: "main",
    snapshotId: OLDEST_RETAINED_SNAPSHOT,
    schemaId: 0,
    revision: `main@snapshot-${OLDEST_RETAINED_SNAPSHOT}·schema-0`,
    purpose: "Independent historical Session opened from the retained inventory",
    activeIdentities: HISTORICAL_IDENTITIES,
    providerInventory: "disagrees",
  },
  "file-avro": {
    tab: ARTIFACT_TABS.avro,
    sourceName: "avro_append",
    branch: "main",
    snapshotId: 2,
    schemaId: 0,
    revision: "main@snapshot-2·schema-0",
    purpose: "Avro child structure and Physical File Rows",
    activeIdentities: "4 mock",
    providerInventory: "agrees",
  },
  "file-dv": {
    tab: ARTIFACT_TABS.dv,
    sourceName: "pk_dv",
    branch: "main",
    snapshotId: 4,
    schemaId: 0,
    revision: "main@snapshot-4·schema-0",
    purpose: "Historical non-empty deletion-vector declaration",
    activeIdentities: "2 mock",
    providerInventory: "agrees",
  },
  "file-hash": {
    tab: ARTIFACT_TABS.hash,
    sourceName: "dynamic_pk",
    branch: "main",
    snapshotId: 1,
    schemaId: 0,
    revision: "main@snapshot-1·schema-0",
    purpose: "Dynamic buckets and HASH payload shards",
    activeIdentities: "6 mock",
    providerInventory: "agrees",
  },
};

/** Open-retained Snapshot generation, newest first, bounded before the tail. */
const RETAINED_HISTORY: ReadonlyArray<{ snapshot: number; commitKind: string }> =
  Array.from({ length: RETAINED_SNAPSHOTS }, (_, index) => {
    const snapshot = HEAD_SNAPSHOT - index;
    return { snapshot, commitKind: snapshot % 5 === 0 ? "COMPACT" : "APPEND" };
  });

const PARTITIONS: ReadonlyArray<{
  id: "east" | "west";
  label: string;
  files: number;
  records: string;
  bytes: string;
}> = [
  { id: "east", label: "region=east / ingest_date=2026-02-14", files: 104, records: "2.41 M", bytes: "mock 3.9 GiB" },
  { id: "west", label: "region=west / ingest_date=NULL", files: 82, records: "1.87 M", bytes: "mock 3.1 GiB" },
];

function partitionSpec(id: "east" | "west") {
  return PARTITIONS.find((partition) => partition.id === id) ?? PARTITIONS[0];
}

/** One retained bucket's active Data File Identities — a real ledger length. */
function fileLedgerFor(partition: "east" | "west", bucket: 0 | 1) {
  const total = Math.floor(partitionSpec(partition).files / 2);
  return Array.from({ length: total }, (_, index) => ({
    name: `data-evidence-${partition}-b${bucket}-${String(index).padStart(4, "0")}-9f3c17d2a4e8.parquet`,
    level: index < 3 ? "L0" : "L5",
  }));
}

const INITIAL_STATE: PrototypeState = {
  tabs: [HEAD_TAB, RUN_TAB],
  activeTabId: HEAD_TAB.id,
  routes: { "file-head": "current" },
  artifact: "dv",
  selectedPartition: "east",
  selectedBucket: 0,
};

export function PaimonDeepInspectionPrototype() {
  return (
    <PrototypeHarness variants={VARIANTS} switcherClassName="pdi-switcher">
      {(variant) => <PrototypeWorkbench variant={variant} />}
    </PrototypeHarness>
  );
}

function PrototypeWorkbench({ variant }: { variant: VariantKey }) {
  const { resolvedMode } = useTheme();
  const { setTone } = useSurfaceTone();
  const [workspace, setWorkspace] = useState<PrototypeState>(INITIAL_STATE);
  const [dockState, setDockState] = useState<WorkbenchLayoutState>(
    createWorkbenchLayout,
  );
  const [viewport, setViewport] = useState({ width: 1280, height: 720 });
  // The cross-Tab fixture jumper is review scaffolding, not one of the three
  // navigation hypotheses. It stays folded away so each variant has to reach
  // all six accounts through its own affordances.
  const [walkthroughOpen, setWalkthroughOpen] = useState(false);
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

  // The product ThemeProvider owns `data-theme`, and the Appearance menu below
  // is the only tone control on this page. Mirroring its resolved mode keeps
  // the harness tone — and so the review chrome — on the same page as the
  // Workbench instead of following the OS independently.
  useEffect(() => {
    setTone(resolvedMode);
  }, [resolvedMode, setTone]);

  const transitionDock = useCallback((transition: WorkbenchLayoutTransition) => {
    setDockState((current) => {
      const outcome = transitionWorkbenchLayout(current, transition);
      return outcome.ok ? outcome.state : current;
    });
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
    partitionKeys: activeSpec.sourceName === "partitioned_buckets" ? ["region", "ingest_date"] : [],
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
    onRevealPreview: () => transitionDock({ type: "view.reveal", view: "preview" }),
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
              <div className="pdi-walkthrough">
                <button
                  type="button"
                  className="pdi-walkthrough-toggle"
                  aria-expanded={walkthroughOpen}
                  onClick={() => setWalkthroughOpen((open) => !open)}
                >
                  <WorkbenchIcon name={walkthroughOpen ? "chevronDown" : "chevron"} />
                  <span>Fixture walkthrough</span>
                  <small>Review scaffolding · every variant must reach these six accounts on its own</small>
                </button>
                {walkthroughOpen && (
                  <ScenarioRail
                    active={scenario}
                    activeTab={activeTab}
                    activeSpec={activeSpec}
                    artifact={workspace.artifact}
                    onSelect={selectWalkthroughScenario}
                  />
                )}
              </div>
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
  onRevealPreview(): void;
  onPartition(partition: "east" | "west"): void;
  onBucket(bucket: 0 | 1): void;
}

function VariantA(props: VariantProps) {
  const stageRef = useRef<HTMLElement>(null);
  const [focused, setFocused] = useState<string | null>(null);
  const steps = spineFor(props.scenario);
  const limitAnchor = limitAnchorFor(props.scenario);
  // The spine is variant A's whole hypothesis, so each step has to actually
  // land on the evidence it names instead of describing it from a distance.
  useEffect(() => setFocused(null), [props.scenario]);
  useEffect(() => {
    const target = focused
      ? stageRef.current?.querySelector<HTMLElement>(`[data-pdi-anchor="${focused}"]`)
      : null;
    if (!target) return;
    target.classList.add("is-spine-focus");
    target.scrollIntoView({ block: "nearest" });
    return () => target.classList.remove("is-spine-focus");
  }, [focused]);
  return (
    <div className="pdi-variant pdi-variant-a">
      <aside className="pdi-explanation-spine" aria-label="Evidence explanation spine">
        <span className="pdi-kicker">WHY THIS CLAIM HOLDS</span>
        {steps.map((step, index) => (
          <button
            type="button"
            className={`pdi-spine-step ${focused === step.anchor ? "is-active" : ""}`}
            key={step.title}
            aria-label={`Step ${index + 1}: ${step.title} — reveal ${step.target}`}
            onClick={() => setFocused(step.anchor)}
          >
            <span>{index + 1}</span>
            <div>
              <strong>{step.title}</strong>
              <small>{step.detail}</small>
              <i>{step.target} →</i>
            </div>
          </button>
        ))}
        <div className="pdi-spine-limit">
          <strong>Causal limit</strong>
          <span>{limitFor(props.scenario)}</span>
          <button type="button" className={focused === limitAnchor ? "is-active" : ""} onClick={() => setFocused(limitAnchor)}>Show the account that excludes it →</button>
        </div>
      </aside>
      <section className="pdi-route-stage" ref={stageRef}>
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
  const [selectedTerm, setSelectedTerm] = useState<string | null>(null);
  // Master/detail is the whole claim of this variant, so the ledger row — not
  // the account chosen elsewhere — is what the right rail inspects.
  const selected = rows.find((row) => row.term === selectedTerm) ?? rows[0];
  return (
    <div className="pdi-variant pdi-variant-c">
      <nav className="pdi-dense-index" aria-label="Diagnostic ledger index">
        {(["owned", "foreign"] as const).map((group) => (
          <Fragment key={group}>
            <span className="pdi-kicker">{group === "owned" ? "THIS SESSION" : "OPENS ANOTHER SESSION"}</span>
            {SCENARIOS.filter((item) => ownedByActiveTab(item.key, props.activeTab) === (group === "owned")).map((item) => {
              const target = scenarioTarget(item.key, props.activeTab, props.activeSpec, props.state.artifact);
              return (
                <button
                  key={item.key}
                  type="button"
                  className={props.scenario === item.key ? "is-active" : ""}
                  aria-current={props.scenario === item.key ? "page" : undefined}
                  aria-label={`${item.label} · ${target}`}
                  onClick={() => props.onWalkthrough(item.key)}
                >
                  <WorkbenchIcon name={item.icon} />
                  <span><em>{item.short}</em><small>{target}</small></span>
                </button>
              );
            })}
          </Fragment>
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
            <button
              type="button"
              role="row"
              key={row.term}
              aria-selected={row.term === selected.term}
              className={row.term === selected.term ? "is-selected" : ""}
              onClick={() => setSelectedTerm(row.term)}
            >
              <strong role="cell">{row.term}</strong>
              <code role="cell">{row.value}</code>
              <span role="cell">{row.provenance}</span>
              <span role="cell" className={`pdi-status is-${row.tone}`}>{row.coverage}</span>
            </button>
          ))}
        </div>
      </section>
      <aside className="pdi-dense-inspector">
        <span className="pdi-kicker">SELECTED EVIDENCE</span>
        <strong>{selected.term}</strong>
        <dl>
          <div><dt>Account</dt><dd>{titleFor(props.scenario)}</dd></div>
          <div><dt>Value</dt><dd><code>{selected.value}</code></dd></div>
          <div><dt>Provenance</dt><dd>{selected.provenance}</dd></div>
          <div><dt>Coverage</dt><dd><span className={`pdi-status is-${selected.tone}`}>{selected.coverage}</span></dd></div>
          <div><dt>Owner</dt><dd>{props.activeTab.kind === "run" ? "Run Tab" : "File Tab / Session"}</dd></div>
          <div><dt>Identity</dt><dd><code>{props.activeTab.kind === "run" ? props.activeTab.runId : props.activeSpec.revision}</code></dd></div>
          <div><dt>Authority</dt><dd>Browser Mock only · 0 source reads</dd></div>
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
    case "change": return `partitioned_buckets · s${OLDEST_RETAINED_SNAPSHOT} → s${HEAD_SNAPSHOT}`;
    case "layout": return "partitioned_buckets";
    case "scan": return "Run 01 · partitioned_buckets";
    case "physical": return artifactSpec(artifact).sourceName;
  }
}

/**
 * Whether the active Tab already owns this account, or reaching it means
 * opening or focusing a different Session. Variant C's index is scoped by this
 * rather than being a flat list of the whole fixture.
 */
function ownedByActiveTab(scenario: ScenarioKey, activeTab: PrototypeTab): boolean {
  if (activeTab.kind === "run") return scenario === "scan";
  if (activeTab.id === HEAD_TAB.id) return scenario === "current" || scenario === "history" || scenario === "layout";
  if (activeTab.id === HISTORY_TAB.id) return scenario === "current" || scenario === "change";
  return scenario === "current" || scenario === "physical";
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
  const envelope = envelopeFor(props.scenario, props.activeSpec);
  return (
    <header className={`pdi-route-heading is-${props.mode}`}>
      <div>
        <span className="pdi-kicker">{props.activeTab.kind === "run" ? "IMMUTABLE RUN EVIDENCE" : "REVISION-BOUND STRUCTURE"}</span>
        <h1>{titleFor(props.scenario)}</h1>
        <p>{subtitleFor(props.scenario)}</p>
      </div>
      <div className="pdi-heading-badges">
        <span className="pdi-status is-mock">MOCK</span>
        <span className={`pdi-status is-${envelope.tone}`} title={envelope.detail}>{envelope.label}</span>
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
  const head = props.activeSpec.tab.id === HEAD_TAB.id;
  const agrees = props.activeSpec.providerInventory === "agrees";
  return (
    <div className="pdi-evidence-stack">
      <div className="pdi-metric-grid">
        <Metric label="Bound Snapshot" value={`#${props.activeSpec.snapshotId}`} note="selected root" tone="snapshot" />
        <Metric label="Exact Schema" value={`#${props.activeSpec.schemaId}`} note="referenced by Snapshot" tone="schema" />
        <Metric label="Active identities" value={props.activeSpec.activeIdentities} note="Manifest-derived" tone="data" />
        <Metric label="Query gate" value={agrees ? "Enabled" : "Withheld"} note={`provider inventory ${props.activeSpec.providerInventory}`} tone={agrees ? "positive" : "limit"} />
      </div>
      <section className="pdi-account-panel">
        <PanelTitle icon="evidence" title="Current Revision Account" subtitle="Sections remain distinct even when shown together" />
        <div className="pdi-account-sections">
          <AccountSection
            title="Revision roots"
            status="complete"
            anchor="revision-roots"
            detail={`${props.activeSpec.revision} · immutable for this Session`}
            openLabel={historical ? "ordered Revision Change" : "History Inventory"}
            onOpen={historical
              ? () => props.onFileRoute(HISTORY_TAB.id, "change")
              : head ? () => props.onFileRoute(HEAD_TAB.id, "history") : undefined}
          />
          <AccountSection
            title="Manifest ledger"
            status="complete"
            anchor="manifest-ledger"
            detail="Occurrence → shared Artifact → Entry occurrence → Data identity"
            openLabel="Data File Identity ledger"
            onOpen={head ? () => props.onFileRoute(HEAD_TAB.id, "layout") : undefined}
          />
          <AccountSection
            title="Active-file account"
            status="complete"
            anchor="active-files"
            detail={historical
              ? `Snapshot ${OLDEST_RETAINED_SNAPSHOT} membership, independent from head`
              : `${props.activeSpec.activeIdentities} unique active Parquet identities; membership is not drill-in capability`}
          />
          <AccountSection
            title="Layout account"
            status="complete"
            anchor="layout-account"
            detail={historical ? "Historical physical layout retained" : `east/west · buckets 0/1 · ${HEAD_RECORDS} physical records`}
            openLabel="Partition / bucket + Preview"
            onOpen={head ? () => { props.onFileRoute(HEAD_TAB.id, "layout"); props.onRevealPreview(); } : undefined}
          />
          <AccountSection
            title="Provider cross-check"
            status={props.activeSpec.providerInventory}
            tone={agrees ? "complete" : "limit"}
            anchor="cross-check"
            detail={agrees
              ? "Query-readable inventory is an independent check, not the membership authority"
              : `Provider lists ${HISTORICAL_PROVIDER_IDENTITIES} identities against ${props.activeSpec.activeIdentities} admitted; the Manifest ledger stays authoritative and the Query gate stays shut`}
          />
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
        <div className="pdi-history-summary" data-pdi-anchor="inventory">
          <div><span>Inventory identity</span><code>history.mock.partitioned.{HEAD_SNAPSHOT}</code></div>
          <div><span>Selected branch</span><strong>main</strong></div>
          <div><span>Observed head</span><strong>Snapshot {HEAD_SNAPSHOT}</strong></div>
          <div><span>Coverage</span><strong className="pdi-limit">terminal {HEAD_SNAPSHOT}…{OLDEST_RETAINED_SNAPSHOT}</strong></div>
        </div>
        <div className="pdi-history-table" role="table" aria-label="Mock retained Snapshot history" data-pdi-anchor="selectors">
          <div role="row" className="pdi-history-row is-header">
            <span>Snapshot</span><span>Schema</span><span>Commit kind</span><span>Selection</span>
          </div>
          {RETAINED_HISTORY.map((entry) => (
            <div role="row" className={entry.snapshot === HEAD_SNAPSHOT ? "pdi-history-row is-current" : "pdi-history-row"} key={entry.snapshot}>
              <strong>#{entry.snapshot}</strong>
              <code>schema-0</code>
              <span>{entry.commitKind}</span>
              {entry.snapshot === HEAD_SNAPSHOT ? (
                <span className="pdi-status is-complete">bound Session</span>
              ) : entry.snapshot === OLDEST_RETAINED_SNAPSHOT ? (
                <button type="button" onClick={() => props.onOpenHistorical("current")}>
                  {opened ? "Focus Session" : "Open as new Session"}
                </button>
              ) : (
                <button type="button" disabled title={`Only Snapshot ${OLDEST_RETAINED_SNAPSHOT} is wired in this compact walkthrough`}>Retained selector</button>
              )}
            </div>
          ))}
          <div role="row" className="pdi-history-row is-terminal">
            <strong>—</strong>
            <code>—</code>
            <span>Snapshots {OLDEST_RETAINED_SNAPSHOT - 1}…1 expired</span>
            <span className="pdi-status is-limit">terminal</span>
          </div>
        </div>
      </section>
      <div className="pdi-callout is-warning" data-pdi-anchor="terminal">
        <WorkbenchIcon name="error" />
        <div><strong>This generation is terminal, not complete.</strong><span>{RETAINED_SNAPSHOTS} of {HEAD_SNAPSHOT} committed Snapshots are retained. The branch tail is gone, so no Revision Change against Snapshot 1 can be admitted from here.</span></div>
      </div>
      <div className="pdi-callout is-info" data-pdi-anchor="new-session">
        <WorkbenchIcon name="duplicate" />
        <div><strong>Selection never rebinds this File Tab.</strong><span>Snapshot {OLDEST_RETAINED_SNAPSHOT} opens a complete, independent Session and mints new opaque references.</span></div>
      </div>
      <RouteActions {...props} />
    </div>
  );
}

function RevisionChangeEvidence(props: VariantProps) {
  return (
    <div className="pdi-evidence-stack">
      <div className="pdi-revision-pair" data-pdi-anchor="endpoints">
        <RevisionCard role="BASELINE" snapshot={OLDEST_RETAINED_SNAPSHOT} files={HISTORICAL_IDENTITIES} rows="physical mock" />
        <div className="pdi-revision-link" data-pdi-anchor="ordering"><WorkbenchIcon name="arrow" /><span>ordered on main · {RETAINED_SNAPSHOTS - 1} commits apart</span></div>
        <RevisionCard role="SUBJECT" snapshot={HEAD_SNAPSHOT} files={HEAD_IDENTITIES} rows={`${HEAD_RECORDS} physical`} />
      </div>
      <section className="pdi-account-panel">
        <PanelTitle icon="duplicate" title="Revision Change Account" subtitle="Pure derivation over two independently admitted Current Revision Accounts" />
        <div className="pdi-change-grid" data-pdi-anchor="derived">
          <ChangeRow area="Schema" claim="Unchanged · Schema 0" basis="stable field IDs" />
          <ChangeRow area="Membership" claim="Added and removed identity sets" basis="full Paimon Data File Identity" />
          <ChangeRow area="Layout" claim="east/west and buckets 0/1 at subject" basis="compatible Partition Identity + Bucket Coordinate" />
          <ChangeRow area="Compaction" claim="No input/output lineage claimed" basis="commit kind + membership changes only" tone="limit" anchor="compaction" />
        </div>
      </section>
      <div className="pdi-callout is-warning"><WorkbenchIcon name="error" /><div><strong>Not general Comparison</strong><span>Closing either Session removes this derived relationship; side-by-side Tabs alone prove nothing.</span></div></div>
      <RouteActions {...props} />
    </div>
  );
}

function LayoutEvidence(props: VariantProps) {
  const selected = partitionSpec(props.state.selectedPartition);
  const ledger = fileLedgerFor(props.state.selectedPartition, props.state.selectedBucket);
  return (
    <div className="pdi-layout-account">
      <div className="pdi-partition-list" role="listbox" aria-label="Partition identities" data-pdi-anchor="partition">
        <span className="pdi-kicker">PARTITION IDENTITIES</span>
        {PARTITIONS.map((partition) => (
          <button
            key={partition.id}
            type="button"
            role="option"
            aria-selected={props.state.selectedPartition === partition.id}
            className={props.state.selectedPartition === partition.id ? "is-active" : ""}
            onClick={() => props.onPartition(partition.id)}
          >
            <span><WorkbenchIcon name="folderOpen" /><strong>{partition.label}</strong></span>
            <small>{partition.files} files · {partition.records} physical records · {partition.bytes}</small>
          </button>
        ))}
      </div>
      <section className="pdi-account-panel">
        <PanelTitle icon="dataFile" title={selected.label} subtitle="Typed values derived from raw BinaryRow + Schema 0 · NULL is a partition value, not a missing one" />
        <div className="pdi-bucket-grid" data-pdi-anchor="bucket">
          {[0, 1].map((bucket) => (
            <button
              key={bucket}
              type="button"
              className={props.state.selectedBucket === bucket ? "is-active" : ""}
              onClick={() => props.onBucket(bucket as 0 | 1)}
            >
              <span>Bucket {bucket}</span>
              <strong>{fileLedgerFor(props.state.selectedPartition, bucket as 0 | 1).length} active files</strong>
              <small>fixed mode · file totalBuckets 2</small>
            </button>
          ))}
        </div>
        <div className="pdi-file-ledger" data-pdi-anchor="physical">
          {ledger.map((file) => (
            <div key={file.name}><code>{file.name}</code><span>{file.level}</span><span>active</span></div>
          ))}
        </div>
        <p className="pdi-panel-note">{ledger.length} retained Data File Identities in this bucket. Preview owns the bounded <strong>Physical File Rows</strong>. This Editor account owns identity and layout evidence, not logical table rows.</p>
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
        <div className="pdi-scan-input" data-pdi-anchor="run-input">
          <code>SELECT region, id, payload FROM data WHERE region = 'east' AND id = 2</code>
          <div><span>Projection</span><strong>field IDs 0, 1, 2</strong></div>
          <div><span>Translated predicate</span><strong>AND(eq(field#0,"east"), eq(field#1,2))</strong></div>
          <div><span>Residual</span><strong>none · MOCK</strong></div>
        </div>
      </section>
      <section className="pdi-account-panel">
        <PanelTitle icon="plan" title="Metadata Planning Funnel" subtitle="Applicability, producer reporting, and collection coverage stay orthogonal" />
        <div className="pdi-funnel" data-pdi-anchor="planning">
          <FunnelStage label="Manifest candidates" before="38 mock" after="2 mock" state="applied · reported" />
          <FunnelStage label="Partition identities" before="2" after="1 mock" state="applied · reported" />
          <FunnelStage label="Bucket coordinates" before="2" after="1 mock" state="applied · reported" />
          <FunnelStage label="Planned splits" before="—" after="1 mock" state="complete · illustrative" />
        </div>
      </section>
      <div className="pdi-plane-strip" data-pdi-anchor="observations">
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
      <div className="pdi-artifact-tabs" role="tablist" aria-label="Physical artifact families" data-pdi-anchor="artifact">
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
        <div className="pdi-definition-grid" data-pdi-anchor="capability">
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
      <section className="pdi-account-panel pdi-live-detail" data-pdi-anchor="live">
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
        <div className="pdi-definition-grid" data-pdi-anchor="capability">
          <Definition term="Associated identity" value="data-b628…parquet · exact reference" />
          <Definition term="Declared range" value="offset 1 · length 22" />
          <Definition term="Declared cardinality" value="1 physical position" />
          <Definition term="Index file" value="31 bytes · retained witness" />
        </div>
      </section>
      <section className="pdi-account-panel pdi-live-detail" data-pdi-anchor="live">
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
        <div className="pdi-definition-grid" data-pdi-anchor="capability">
          <Definition term="Bucket mode" value="dynamic primary-key · bucket=-1" />
          <Definition term="Actual buckets" value="0, 1, 2, 3" />
          <Definition term="Shard coverage" value="bucket 3 · 2 declared rows" />
          <Definition term="Capability basis" value="prisenaOwnedPinnedFormat · proposed" />
        </div>
      </section>
      <section className="pdi-account-panel pdi-live-detail" data-pdi-anchor="live">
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
    return <button className="pdi-primary-action" type="button" onClick={() => props.onOpenHistorical("current")}><WorkbenchIcon name="duplicate" />Open Snapshot {OLDEST_RETAINED_SNAPSHOT} as a new Session</button>;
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
    return <div className="pdi-action-row"><button type="button" onClick={() => props.onFileRoute(HISTORY_TAB.id, "current")}>Focus Snapshot {OLDEST_RETAINED_SNAPSHOT} Current Account</button><button type="button" onClick={() => props.onWalkthrough("history")}>Open partitioned_buckets History Inventory</button></div>;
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
      <button type="button" className={activeSpec.sourceName === "partitioned_buckets" ? "is-active" : ""} onClick={onOpenCurrent}><WorkbenchIcon name="paimon" /><span>partitioned_buckets</span><small>s{HEAD_SNAPSHOT}</small></button>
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

function AccountSection({ title, status, tone = "complete", anchor, detail, openLabel, onOpen }: { title: string; status: string; tone?: "complete" | "mock" | "limit"; anchor?: string; detail: string; openLabel?: string; onOpen?(): void }) {
  return <div className="pdi-account-section" data-pdi-anchor={anchor}><span className={`pdi-status is-${tone}`}>{status}</span><strong>{title}</strong><p>{detail}</p>{onOpen ? <button type="button" aria-label={`Open ${openLabel ?? title}`} onClick={onOpen}>→</button> : <span aria-hidden="true" />}</div>;
}

function RevisionCard({ role, snapshot, files, rows }: { role: string; snapshot: number; files: string; rows: string }) {
  return <article className="pdi-revision-card"><span>{role}</span><strong>Snapshot {snapshot}</strong><code>main@snapshot-{snapshot}·schema-0</code><small>{files} identities · {rows}</small></article>;
}

function ChangeRow({ area, claim, basis, tone = "normal", anchor }: { area: string; claim: string; basis: string; tone?: "normal" | "limit"; anchor?: string }) {
  return <div className={tone === "limit" ? "is-limit" : ""} data-pdi-anchor={anchor}><strong>{area}</strong><span>{claim}</span><small>{basis}</small></div>;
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
      { term: "Active identities", value: props.activeSpec.activeIdentities, provenance: "Manifest-derived", coverage: "complete", tone: "complete" },
      { term: "Provider inventory", value: props.activeSpec.providerInventory, provenance: "pinned provider", coverage: props.activeSpec.providerInventory === "agrees" ? "complete" : "disagrees", tone: props.activeSpec.providerInventory === "agrees" ? "complete" : "limit" },
      { term: "Logical row count", value: "not in this account", provenance: "causal limit", coverage: "n/a", tone: "limit" },
    ];
    case "history": return [
      { term: "Inventory identity", value: `history.mock.partitioned.${HEAD_SNAPSHOT}`, provenance: "Open retained", coverage: "terminal", tone: "limit" },
      { term: "Snapshot roots", value: `${OLDEST_RETAINED_SNAPSHOT}…${HEAD_SNAPSHOT} of ${HEAD_SNAPSHOT}`, provenance: "selected main branch", coverage: `${RETAINED_SNAPSHOTS} retained`, tone: "limit" },
      { term: "Schema roots", value: "0", provenance: "fixed upper bound", coverage: "complete", tone: "complete" },
      { term: "Historical graphs", value: "not retained here", provenance: "new Session on selection", coverage: "n/a", tone: "limit" },
    ];
    case "change": return [
      { term: "Relationship", value: `Snapshot ${OLDEST_RETAINED_SNAPSHOT} → ${HEAD_SNAPSHOT}`, provenance: "ordered same branch", coverage: "complete", tone: "complete" },
      { term: "Schema", value: "unchanged Schema 0", provenance: "stable field IDs", coverage: "complete", tone: "complete" },
      { term: "Membership", value: "identity set difference", provenance: "full native keys", coverage: "complete mock", tone: "mock" },
      { term: "Compaction lineage", value: "not claimed", provenance: "causal limit", coverage: "n/a", tone: "limit" },
    ];
    case "layout": return [
      { term: "Partition", value: partitionSpec(props.state.selectedPartition).label, provenance: "BinaryRow + Schema 0", coverage: "complete", tone: "complete" },
      { term: "Bucket", value: `${props.state.selectedBucket} / total 2`, provenance: "file-written coordinate", coverage: "complete", tone: "complete" },
      { term: "Physical records", value: `${HEAD_RECORDS} at head`, provenance: "unique active identities", coverage: "complete", tone: "complete" },
      { term: "Logical rows", value: "separate Query oracle", provenance: "provider read after merge and DV masking", coverage: "separate", tone: "limit" },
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

/**
 * Each step names the evidence it rests on, so variant A's spine can put that
 * evidence on screen rather than describing it from a distance.
 */
function spineFor(scenario: ScenarioKey): Array<{ title: string; detail: string; target: string; anchor: string }> {
  switch (scenario) {
    case "current": return [
      { title: "Bind one Revision", detail: "Snapshot + exact Schema inside one Session", target: "Revision roots", anchor: "revision-roots" },
      { title: "Replay retained ledgers", detail: "Occurrence, Artifact, Entry, and identity stay distinct", target: "Manifest ledger", anchor: "manifest-ledger" },
      { title: "Explain admitted state", detail: "Membership and provider readability are separate", target: "Provider cross-check", anchor: "cross-check" },
    ];
    case "history": return [
      { title: "Freeze the inventory", detail: "One Open-retained complete-or-terminal generation", target: "Inventory identity", anchor: "inventory" },
      { title: "Choose an opaque selector", detail: "No path, tag text, or lazy source read crosses UI", target: "Retained selectors", anchor: "selectors" },
      { title: "Open a new Session", detail: "Historical Revision gets a complete independent account", target: "Independent Session", anchor: "new-session" },
    ];
    case "change": return [
      { title: "Admit both endpoints", detail: "Each has its own Current Revision Account", target: "Baseline / subject", anchor: "endpoints" },
      { title: "Prove branch order", detail: `One retained Inventory relates Snapshot ${OLDEST_RETAINED_SNAPSHOT} and ${HEAD_SNAPSHOT}`, target: "Ordering", anchor: "ordering" },
      { title: "Derive differences", detail: "Stable field IDs and exact native comparison keys only", target: "Derived claims", anchor: "derived" },
    ];
    case "layout": return [
      { title: "Decode partition identity", detail: "Raw BinaryRow remains authority", target: "Partition identities", anchor: "partition" },
      { title: "Bind bucket coordinate", detail: "Mode + partition + ID + file-written total", target: "Bucket coordinates", anchor: "bucket" },
      { title: "Project physical account", detail: "File/record aggregates count unique active identities", target: "Identity ledger", anchor: "physical" },
    ];
    case "scan": return [
      { title: "Freeze Run input", detail: "One immutable Run and exact Target Binding", target: "Pushed Scan Input", anchor: "run-input" },
      { title: "Capture same-pass planning", detail: "Pushed inputs, trace, splits, and identity links", target: "Planning funnel", anchor: "planning" },
      { title: "Separate observations", detail: "Planned, opened, and runtime-pruned never collapse", target: "Observation planes", anchor: "observations" },
    ];
    case "physical": return [
      { title: "Identify artifact role", detail: "Paimon owns semantic ancestry", target: "Artifact family", anchor: "artifact" },
      { title: "Resolve family capability", detail: "Avro, DV, and HASH keep distinct contracts", target: "Capability basis", anchor: "capability" },
      { title: "Admit explicit Live detail", detail: "Typed reference + fixed bounds + post-validation", target: "Live Detail", anchor: "live" },
    ];
  }
}

/**
 * How complete the retained evidence behind this route actually is.
 *
 * The fixture is deliberately not complete-by-construction: the retained
 * Snapshot generation is terminal, and the historical Session's provider
 * cross-check disagrees. A variant earns its recommendation by saying so in
 * the heading, before a reviewer follows a deeper link.
 */
function envelopeFor(scenario: ScenarioKey, spec: FileSpec): { label: string; tone: "complete" | "mock" | "limit"; detail: string } {
  if (scenario === "history") {
    return {
      label: `terminal ${HEAD_SNAPSHOT}…${OLDEST_RETAINED_SNAPSHOT}`,
      tone: "limit",
      detail: `${RETAINED_SNAPSHOTS} of ${HEAD_SNAPSHOT} committed Snapshots are retained; the branch tail expired.`,
    };
  }
  if (scenario === "scan" || scenario === "physical") {
    return {
      label: "illustrative envelope",
      tone: "mock",
      detail: "Deliberate mock counts and decodes; never current product evidence.",
    };
  }
  if (spec.providerInventory === "disagrees") {
    return {
      label: "provider disagrees",
      tone: "limit",
      detail: `The query-readable inventory lists ${HISTORICAL_PROVIDER_IDENTITIES} identities against ${spec.activeIdentities} admitted by the Manifest ledger.`,
    };
  }
  return {
    label: "complete envelope",
    tone: "complete",
    detail: "Every retained ledger this account replays is bounded and fully enumerated.",
  };
}

/** The evidence element that owns the excluded claim named by `limitFor`. */
function limitAnchorFor(scenario: ScenarioKey): string {
  switch (scenario) {
    case "current": return "layout-account";
    case "history": return "selectors";
    case "change": return "compaction";
    case "layout": return "bucket";
    case "scan": return "observations";
    case "physical": return "live";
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

function assertNever(value: never): never {
  throw new Error(`Unexpected prototype value: ${String(value)}`);
}
