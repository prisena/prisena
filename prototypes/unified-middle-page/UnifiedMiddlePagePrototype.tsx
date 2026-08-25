// PROTOTYPE / THROWAWAY. Unified middle-page design language, three variants
// switchable through ?variant=A|B|C inside Prisena's production Workbench
// frame (AppChrome + WorkbenchDockHost + StatusBar). Browser Mock only: no
// native bridge, decoder, source, or remote request.
//
// Plan: three structurally different unified middle-page grammars — A Evidence
// Spine, B Containment Navigator, C Account Grid — each rendering the SAME
// cross-format evidence model (Parquet / Paimon / ORC / CSV / Run).

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { mockOverview, mockPaimonOverview } from "../../src/mockData";
import type { FileOverview } from "../../src/types";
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
import { PrototypeSwitcher, type PrototypeVariant } from "../PrototypeSwitcher";
import { containmentChain, type InspectionCase, type PageNode, type Tone } from "./evidenceModel";
import { CASES } from "./mockCases";
import { toneClass } from "./evidenceVocabulary";
import { VariantA } from "./VariantA";
import { VariantB } from "./VariantB";
import { VariantC } from "./VariantC";

type VariantKey = "A" | "B" | "C";

const VARIANTS: ReadonlyArray<PrototypeVariant<VariantKey>> = [
  {
    key: "A",
    name: "Evidence Spine",
    stance: "One narrative column: identity → claims → sections → boundary",
  },
  {
    key: "B",
    name: "Containment Navigator",
    stance: "In-page structure tree with a detail canvas",
  },
  {
    key: "C",
    name: "Account Grid",
    stance: "Uniform account cards, no prescribed reading order",
  },
];

const BREADCRUMB_TONE: Record<Tone, string> = {
  file: "is-tone-file",
  schema: "is-tone-schema",
  unit: "is-tone-row-group",
  slice: "is-tone-column-chunk",
  page: "is-tone-page",
  manifest: "is-tone-manifest",
  "data-file": "is-tone-data-file",
  snapshot: "is-tone-manifest",
  run: "is-tone-run",
  data: "is-tone-file",
};

const isDevelopment = import.meta.env.DEV;

function readVariant(): VariantKey {
  const value = new URLSearchParams(window.location.search).get("variant")?.toUpperCase();
  return value === "B" || value === "C" ? value : "A";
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

export function UnifiedMiddlePagePrototype() {
  const [variant, setVariant] = useState<VariantKey>(readVariant);
  const [activeCaseId, setActiveCaseId] = useState<string>(CASES[0].id);
  const [pageByCase, setPageByCase] = useState<Record<string, string>>(() =>
    Object.fromEntries(CASES.map((kase) => [kase.id, kase.rootId])),
  );
  const [dockState, setDockState] = useState<WorkbenchLayoutState>(() => {
    // No bottom Tool Views are mocked here, so start with the Panel hidden.
    const initial = createWorkbenchLayout();
    return {
      ...initial,
      regions: {
        ...initial.regions,
        bottomPanel: { ...initial.regions.bottomPanel, visible: false },
      },
    };
  });
  const [viewport, setViewport] = useState({ width: 1280, height: 720 });
  const rootRef = useRef<HTMLDivElement>(null);

  const activeCase = CASES.find((kase) => kase.id === activeCaseId) ?? CASES[0];
  const activePageId = pageByCase[activeCase.id] ?? activeCase.rootId;
  const activePage = activeCase.pages[activePageId] ?? activeCase.pages[activeCase.rootId];
  const chain = containmentChain(activeCase, activePage.id);

  const availableViews: readonly WorkbenchViewId[] = ["workspaceExplorer", "activeTabOutline"];
  const projection = useMemo(
    () => projectLayoutOrMinimum(dockState, viewport, availableViews),
    // availableViews is a constant literal; dockState/viewport drive projection.
    [dockState, viewport],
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

  const cycleVariant = useCallback(
    (offset: number) => {
      const index = VARIANTS.findIndex((item) => item.key === variant);
      const next = VARIANTS[(index + offset + VARIANTS.length) % VARIANTS.length];
      selectVariant(next.key);
    },
    [selectVariant, variant],
  );

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      const target = event.target as HTMLElement | null;
      if (
        target?.closest(
          "input, textarea, select, button, [contenteditable='true'], [role='tab'], [role='treeitem'], [role='separator']",
        )
      ) {
        return;
      }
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

  const drillTo = useCallback(
    (pageId: string) => {
      setPageByCase((current) => ({ ...current, [activeCase.id]: pageId }));
    },
    [activeCase.id],
  );

  const statusOverview: FileOverview = useMemo(() => {
    if (activeCase.id === "paimon") {
      return { ...mockPaimonOverview, sourceName: "orders" };
    }
    return { ...mockOverview, sourceName: activeCase.tabLabel };
  }, [activeCase]);

  const currentVariant = VARIANTS.find((item) => item.key === variant) ?? VARIANTS[0];

  return (
    <div ref={rootRef} className="prototype-root ump-prototype-root">
      <div className="inspector-workbench ump-workbench" data-variant={variant}>
        <AppChrome
          center={
            <div className="ump-command-center" role="status">
              <WorkbenchIcon name="evidence" />
              <strong>Unified Middle Page</strong>
              <span>{currentVariant.name}</span>
            </div>
          }
          actions={
            <>
              <WorkbenchLayoutControls projection={projection} onTransition={transitionDock} />
              <AppearanceMenu />
            </>
          }
        />

        <WorkbenchDockHost
          state={dockState}
          projection={projection}
          onTransition={transitionDock}
          activity={
            <PrototypeActivity
              explorerVisible={projection.regions.primarySidebar.visible}
              onToggle={() =>
                transitionDock(
                  projection.regions.primarySidebar.visible
                    ? { type: "region.toggle", region: "primarySidebar" }
                    : { type: "view.reveal", view: "workspaceExplorer" },
                )
              }
            />
          }
          editor={
            <PrototypeEditor
              activeCase={activeCase}
              chain={chain}
              onActivateCase={setActiveCaseId}
              onCrumb={drillTo}
            >
              <div className="ump-mock-banner" role="note">
                <strong>PROTOTYPE · BROWSER MOCK</strong>
                <span>
                  One grammar, five targets — same evidence model rendered by variant{" "}
                  {currentVariant.key}
                </span>
              </div>
              <div className="ump-page-scroll">
                {variant === "A" && (
                  <VariantA kase={activeCase} page={activePage} onDrill={drillTo} />
                )}
                {variant === "B" && (
                  <VariantB kase={activeCase} page={activePage} onDrill={drillTo} />
                )}
                {variant === "C" && (
                  <VariantC kase={activeCase} page={activePage} onDrill={drillTo} />
                )}
              </div>
            </PrototypeEditor>
          }
          renderView={(view) => {
            if (view === "workspaceExplorer") {
              return (
                <PrototypeExplorer
                  activeCaseId={activeCase.id}
                  onOpen={(caseId) => setActiveCaseId(caseId)}
                />
              );
            }
            if (view === "activeTabOutline") {
              return (
                <PrototypeOutline
                  kase={activeCase}
                  activePageId={activePage.id}
                  onSelect={drillTo}
                />
              );
            }
            return (
              <div className="ump-tool-empty">
                <strong>Not part of this prototype</strong>
                <span>Only Explorer and Outline are mocked beside the middle page.</span>
              </div>
            );
          }}
        />

        <StatusBar overview={statusOverview} queryRunning={false} browserPreview />
      </div>

      {isDevelopment && (
        <PrototypeSwitcher
          current={currentVariant}
          onPrevious={() => cycleVariant(-1)}
          onNext={() => cycleVariant(1)}
          className="ump-switcher prototype-switcher"
        />
      )}
    </div>
  );
}

function PrototypeEditor({
  activeCase,
  chain,
  onActivateCase,
  onCrumb,
  children,
}: {
  activeCase: InspectionCase;
  chain: PageNode[];
  onActivateCase(caseId: string): void;
  onCrumb(pageId: string): void;
  children: React.ReactNode;
}) {
  return (
    <div className="ump-editor">
      <div className="pane-managed-navigation">
        <div className="pane-tab-bar">
          <div className="pane-local-tabs" role="tablist" aria-label="Prototype target cases">
            {CASES.map((kase) => (
              <div
                key={kase.id}
                className={`workbench-tab ${kase.id === activeCase.id ? "is-active" : ""}`}
                role="presentation"
              >
                <button
                  type="button"
                  role="tab"
                  aria-selected={kase.id === activeCase.id}
                  onClick={() => onActivateCase(kase.id)}
                >
                  <span className={`workbench-tab__icon workbench-icon--${kase.icon}`}>
                    <WorkbenchIcon name={kase.icon} />
                  </span>
                  <span className="workbench-tab__name">{kase.tabLabel}</span>
                </button>
                <span />
              </div>
            ))}
          </div>
          <div className="pane-tab-bar__group-handle" aria-hidden="true" />
        </div>
        <div className="session-navigation">
          <div className="session-route-bar">
            <nav className="structural-breadcrumbs" aria-label="Structural breadcrumb">
              <ol>
                {chain.map((crumb, index) => (
                  <li key={crumb.id}>
                    <button
                      type="button"
                      className={`structural-breadcrumbs__item ${BREADCRUMB_TONE[crumb.tone]}${
                        index === chain.length - 1 ? " is-current" : ""
                      }`}
                      onClick={() => onCrumb(crumb.id)}
                    >
                      <span className="structural-breadcrumbs__item-icon">
                        <WorkbenchIcon name={crumb.icon} />
                      </span>
                      <span className="structural-breadcrumbs__item-label">{crumb.name}</span>
                    </button>
                    {index < chain.length - 1 ? (
                      <span className="structural-breadcrumbs__separator" aria-hidden="true">
                        <WorkbenchIcon name="chevron" />
                      </span>
                    ) : null}
                  </li>
                ))}
              </ol>
            </nav>
          </div>
        </div>
      </div>
      <div className="ump-editor__content">{children}</div>
    </div>
  );
}

function PrototypeActivity({
  explorerVisible,
  onToggle,
}: {
  explorerVisible: boolean;
  onToggle(): void;
}) {
  return (
    <nav className="activity-bar ump-activity" aria-label="Prototype activity bar">
      <div className="activity-bar__views">
        <button
          type="button"
          className={`activity-bar__item ${explorerVisible ? "is-active" : ""}`}
          aria-label="Toggle Explorer"
          aria-pressed={explorerVisible}
          onClick={onToggle}
        >
          <WorkbenchIcon name="explorer" />
        </button>
      </div>
      <span title="Browser Mock only">M</span>
    </nav>
  );
}

function PrototypeExplorer({
  activeCaseId,
  onOpen,
}: {
  activeCaseId: string;
  onOpen(caseId: string): void;
}) {
  return (
    <div className="ump-explorer">
      <p className="ump-explorer__root">
        <WorkbenchIcon name="root" /> Browser Mock / warehouse
      </p>
      <ul>
        {CASES.map((kase) => (
          <li key={kase.id}>
            <button
              type="button"
              className={kase.id === activeCaseId ? "is-active" : undefined}
              onClick={() => onOpen(kase.id)}
            >
              <span className={`workbench-icon--${kase.icon}`}>
                <WorkbenchIcon name={kase.icon} />
              </span>
              <span className="ump-explorer__name">{kase.tabLabel}</span>
              <span className="ump-explorer__status">{kase.statusLine}</span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

function OutlineNode({
  kase,
  nodeId,
  depth,
  activePageId,
  onSelect,
}: {
  kase: InspectionCase;
  nodeId: string;
  depth: number;
  activePageId: string;
  onSelect(pageId: string): void;
}) {
  const node = kase.pages[nodeId];
  if (!node) return null;
  return (
    <>
      <button
        type="button"
        className={`ump-outline__item ${toneClass(node.tone)}${
          nodeId === activePageId ? " is-active" : ""
        }`}
        style={{ paddingInlineStart: `${8 + depth * 12}px` }}
        onClick={() => onSelect(nodeId)}
      >
        <WorkbenchIcon name={node.icon} />
        <span>{node.name}</span>
      </button>
      {(node.children ?? []).map((childId) => (
        <OutlineNode
          key={childId}
          kase={kase}
          nodeId={childId}
          depth={depth + 1}
          activePageId={activePageId}
          onSelect={onSelect}
        />
      ))}
    </>
  );
}

function PrototypeOutline({
  kase,
  activePageId,
  onSelect,
}: {
  kase: InspectionCase;
  activePageId: string;
  onSelect(pageId: string): void;
}) {
  return (
    <div className="ump-outline">
      <OutlineNode
        kase={kase}
        nodeId={kase.rootId}
        depth={0}
        activePageId={activePageId}
        onSelect={onSelect}
      />
      <p className="ump-outline__note">
        The Outline projects the same containment addresses every variant navigates.
      </p>
    </div>
  );
}
