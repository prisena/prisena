// Three Plan Map seam variants, switchable via ?variant=.
// PROTOTYPE ONLY: generated Plan Projection fixtures, no Tauri bridge or Raw parsing.

import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
} from "react";
import {
  PrototypeSwitcher,
  type PrototypeVariant,
} from "../PrototypeSwitcher";

type VariantKey = "A" | "B" | "C";
type ArtifactId = "logical.optimized.mock" | "physical.executed.mock";
type SurfaceMode = "map" | "raw";
type Representation = "outline" | "focus" | "topology";

interface DemoNode {
  id: string;
  parentId: string | null;
  childIds: string[];
  depth: number;
  descendantCount: number;
  nativeKind: string;
  nativeLabel: string;
  metricName: string;
  metricValue: string;
  metricUnit: "nanoseconds" | "rows" | "bytes";
}

interface DemoArtifact {
  id: ArtifactId;
  phase: string;
  name: string;
  completeness: "complete" | "truncated";
  projectionSchema: "prisena.operator-graph@1";
  nodes: DemoNode[];
  byId: ReadonlyMap<string, DemoNode>;
  raw: string;
}

interface ViewportSize {
  width: number;
  height: number;
}

interface ArtifactMapState {
  query: string;
  collapsedNodeIds: string[];
  selectedNodeId: string;
  activeMatchIndex: number;
  manualScale: number;
  fitWidth: boolean;
  scrollTop: number;
  viewport: ViewportSize;
  lastIntent: string;
}

interface DerivedMap {
  visibleNodes: DemoNode[];
  matchIds: string[];
  hiddenMatchCount: number;
  selectedIndex: number;
  effectiveScale: number;
  rowHeight: number;
  contentHeight: number;
  clampedScrollTop: number;
  start: number;
  end: number;
  rendered: Array<{ node: DemoNode; index: number }>;
  maxDepth: number;
}

const variants: Array<PrototypeVariant<VariantKey>> = [
  {
    key: "A",
    name: "Topology Ledger",
    stance: "One deep View Module + one event sink",
  },
  {
    key: "B",
    name: "Scene Protocol",
    stance: "Pure transitions + compiled-in Representations",
  },
  {
    key: "C",
    name: "Direct Surface",
    stance: "Trivial caller + opaque restoration store",
  },
];

const artifacts: Record<ArtifactId, DemoArtifact> = {
  "logical.optimized.mock": buildArtifact({
    id: "logical.optimized.mock",
    phase: "Optimized Logical",
    name: "Optimized logical plan",
    nodeCount: 168,
    completeness: "complete",
    seed: 3,
  }),
  "physical.executed.mock": buildArtifact({
    id: "physical.executed.mock",
    phase: "Executed Physical",
    name: "Executed physical plan",
    nodeCount: 236,
    completeness: "truncated",
    seed: 11,
  }),
};

const artifactOrder = Object.keys(artifacts) as ArtifactId[];
const isDevelopment = Boolean(
  (import.meta as ImportMeta & { env?: { DEV?: boolean } }).env?.DEV,
);

export function PlanMapSeamPrototype() {
  const [variant, setVariant] = useState<VariantKey>(readVariant);

  const moveVariant = useCallback((offset: number) => {
    const currentIndex = variants.findIndex((item) => item.key === variant);
    const next = variants[(currentIndex + offset + variants.length) % variants.length];
    setVariant(next.key);
    const url = new URL(window.location.href);
    url.searchParams.set("variant", next.key);
    window.history.replaceState(null, "", url);
  }, [variant]);

  useEffect(() => {
    const onPopState = () => setVariant(readVariant());
    window.addEventListener("popstate", onPopState);
    return () => window.removeEventListener("popstate", onPopState);
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || isInteractiveTarget(event.target)) return;
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      event.preventDefault();
      moveVariant(event.key === "ArrowLeft" ? -1 : 1);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [moveVariant]);

  const metadata = variants.find((item) => item.key === variant) ?? variants[0];

  return (
    <main className={`pmp-root pmp-root--${variant.toLowerCase()}`}>
      <header className="pmp-lab-banner">
        <div>
          <span className="pmp-badge">PROPOSED · MOCK · THROWAWAY</span>
          <strong>Plan Map interaction &amp; viewport seam</strong>
        </div>
        <p>
          Generated Projection fixtures · Raw remains separate · no Tauri or DataFusion execution
        </p>
      </header>

      <section className="pmp-stage" aria-label={`${metadata.name} prototype`}>
        {variant === "A" ? <VariantA /> : null}
        {variant === "B" ? <VariantB /> : null}
        {variant === "C" ? <VariantC /> : null}
      </section>

      {isDevelopment ? (
        <PrototypeSwitcher
          current={metadata}
          onPrevious={() => moveVariant(-1)}
          onNext={() => moveVariant(1)}
          className="pmp-switcher"
        />
      ) : null}
    </main>
  );
}

function VariantA() {
  const controller = useDemoPlanMapController();
  const [mode, setMode] = useState<SurfaceMode>("map");

  return (
    <article className="pmp-window variant-a">
      <header className="pmp-window-header">
        <div>
          <span>ONE DEEP VIEW MODULE</span>
          <h1>Topology Ledger</h1>
        </div>
        <ArtifactTabs controller={controller} />
        <ModeToggle mode={mode} onChange={setMode} />
      </header>

      <div className="a-body">
        <aside className="a-interface-panel">
          <InterfaceCard
            title="External Interface"
            lines={[
              "<PlanMapModule",
              "  artifact={artifact}",
              "  active={isMap}",
              "  selection={reference}",
              "  onEvent={handleEvent}",
              "/>",
            ]}
            note="Search, folds, scale, viewport, connectors and restoration stay private."
          />
          <StatePanel controller={controller} compact />
        </aside>

        <section className="a-document">
          {mode === "raw" ? (
            <RawEvidence artifact={controller.artifact} onReturn={() => setMode("map")} />
          ) : (
            <>
              <PlanControls controller={controller} tone="ledger" />
              <PathRibbon controller={controller} />
              <div className="a-ledger-grid">
                <div className="a-ledger-heading" aria-hidden="true">
                  <span>CAPTURED INPUT RAIL</span>
                  <span>OPERATOR LEDGER</span>
                  <span>MAP</span>
                </div>
                <div className="a-ledger-surface">
                  <VirtualOperatorSurface controller={controller} appearance="ledger" />
                  <OverviewRail controller={controller} />
                </div>
              </div>
            </>
          )}
        </section>

        <PlanInspector controller={controller} onRaw={() => setMode("raw")} />
      </div>
    </article>
  );
}

function VariantB() {
  const controller = useDemoPlanMapController();
  const [mode, setMode] = useState<SurfaceMode>("map");
  const [representations, setRepresentations] = useState<Record<ArtifactId, Representation>>({
    "logical.optimized.mock": "focus",
    "physical.executed.mock": "topology",
  });
  const representation = representations[controller.artifact.id];

  const setRepresentation = (next: Representation) => {
    setRepresentations((current) => ({
      ...current,
      [controller.artifact.id]: next,
    }));
    controller.noteIntent(`setRepresentation(${next})`);
  };

  return (
    <article className="pmp-window variant-b">
      <header className="b-header">
        <div>
          <span>PURE TRANSITION MODULE</span>
          <h1>Scene Protocol</h1>
        </div>
        <ArtifactTabs controller={controller} />
        <ModeToggle mode={mode} onChange={setMode} />
      </header>

      <div className="b-workspace">
        <aside className="b-command-dock">
          <InterfaceCard
            title="Module Interface"
            lines={[
              "open(projection)",
              "initialize(document, input)",
              "transition(state, intent, env)",
              "captureRestoration(state)",
            ]}
            note="Returns state + bounded scene + generation-tagged DOM effects."
          />
          <SearchControl controller={controller} />
          <div className="b-intents" role="group" aria-label="Plan Map intents">
            <button type="button" onClick={controller.collapseAll}>collapseAll</button>
            <button type="button" onClick={controller.expandAll}>expandAll</button>
            <button type="button" onClick={() => controller.moveSelection("pageDown")}>move(pageDown)</button>
            <button type="button" onClick={controller.toggleFit}>fit(width)</button>
          </div>
          <StatePanel controller={controller} compact />
        </aside>

        <section className="b-scene-column">
          <nav className="b-representations" aria-label="Compiled-in representations">
            {(["outline", "focus", "topology"] as Representation[]).map((item) => (
              <button
                type="button"
                key={item}
                className={representation === item ? "is-active" : ""}
                aria-pressed={representation === item}
                onClick={() => setRepresentation(item)}
              >{capitalize(item)}</button>
            ))}
            <span>{controller.derived.rendered.length} scene nodes / {controller.derived.visibleNodes.length} visible</span>
          </nav>

          {mode === "raw" ? (
            <RawEvidence artifact={controller.artifact} onReturn={() => setMode("map")} />
          ) : representation === "focus" ? (
            <FocusLensScene controller={controller} />
          ) : representation === "topology" ? (
            <TopologyFieldScene controller={controller} />
          ) : (
            <VirtualOperatorSurface controller={controller} appearance="scene" />
          )}

          <footer className="b-effect-shelf">
            <span>viewport Adapter</span>
            <code>observe · scrollTo · focus · scheduleFrame</code>
            <small>stale effect generations are discarded</small>
          </footer>
        </section>

        <PlanInspector controller={controller} onRaw={() => setMode("raw")} />
      </div>
    </article>
  );
}

function VariantC() {
  const controller = useDemoPlanMapController();
  const [mode, setMode] = useState<SurfaceMode>("map");
  const [inspectorOpen, setInspectorOpen] = useState(true);

  return (
    <article className="pmp-window variant-c">
      <header className="c-header">
        <div className="c-title">
          <span>DIRECT SURFACE</span>
          <h1>{controller.artifact.phase}</h1>
          <small>{controller.artifact.name}</small>
        </div>
        <ArtifactTabs controller={controller} compact />
        <ModeToggle mode={mode} onChange={setMode} />
        <button
          type="button"
          className={inspectorOpen ? "is-active" : ""}
          aria-pressed={inspectorOpen}
          onClick={() => setInspectorOpen((current) => !current)}
        >Inspector</button>
      </header>

      <section className="c-canvas-wrap">
        {mode === "raw" ? (
          <RawEvidence artifact={controller.artifact} onReturn={() => setMode("map")} />
        ) : (
          <>
            <div className="c-floating-search"><SearchControl controller={controller} /></div>
            <FocusSpineSurface controller={controller} />
          </>
        )}

        {inspectorOpen ? (
          <div className="c-inspector-overlay">
            <PlanInspector controller={controller} onRaw={() => setMode("raw")} />
          </div>
        ) : null}
      </section>

      <footer className="c-contract-shelf">
        <InterfaceCard
          title="Common caller"
          lines={[
            "<PlanMapView artifact={artifact}",
            "  selection={selection}",
            "  onSelectionChange={select}",
            "  restorationStore={run.planMaps} />",
          ]}
          note="The restoration value is opaque and scoped to Artifact + Projection version."
        />
        <StatePanel controller={controller} />
      </footer>
    </article>
  );
}

function ArtifactTabs({
  controller,
  compact = false,
}: {
  controller: DemoController;
  compact?: boolean;
}) {
  return (
    <div className={`pmp-artifact-tabs${compact ? " is-compact" : ""}`} role="tablist" aria-label="Mock Plan Phase">
      {artifactOrder.map((artifactId) => {
        const artifact = artifacts[artifactId];
        const active = controller.artifact.id === artifactId;
        return (
          <button
            type="button"
            role="tab"
            aria-selected={active}
            className={active ? "is-active" : ""}
            key={artifactId}
            onClick={() => controller.switchArtifact(artifactId)}
          >
            <span>{artifact.phase}</span>
            {!compact ? <small>{artifact.nodes.length} captured nodes</small> : null}
          </button>
        );
      })}
    </div>
  );
}

function ModeToggle({ mode, onChange }: { mode: SurfaceMode; onChange(mode: SurfaceMode): void }) {
  return (
    <div className="pmp-mode-toggle" role="group" aria-label="Plan evidence representation">
      <button type="button" className={mode === "map" ? "is-active" : ""} aria-pressed={mode === "map"} onClick={() => onChange("map")}>Derived Map</button>
      <button type="button" className={mode === "raw" ? "is-active" : ""} aria-pressed={mode === "raw"} onClick={() => onChange("raw")}>Raw · authoritative</button>
    </div>
  );
}

function PlanControls({ controller, tone }: { controller: DemoController; tone: "ledger" }) {
  return (
    <div className={`pmp-controls pmp-controls--${tone}`}>
      <SearchControl controller={controller} />
      <div className="pmp-control-group" role="group" aria-label="Branch visibility">
        <button type="button" onClick={controller.collapseAll}>Collapse all</button>
        <button type="button" disabled={controller.state.collapsedNodeIds.length === 0} onClick={controller.expandAll}>Expand all</button>
      </div>
      <ScaleControl controller={controller} />
      <button type="button" onClick={controller.resetActive}>Reset phase</button>
    </div>
  );
}

function SearchControl({ controller }: { controller: DemoController }) {
  return (
    <div className="pmp-search" role="search">
      <span aria-hidden="true">⌕</span>
      <input
        type="search"
        value={controller.state.query}
        placeholder="Search captured operator identity"
        aria-label="Search captured operators"
        onChange={(event) => controller.setQuery(event.currentTarget.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            controller.moveSearch(event.shiftKey ? -1 : 1);
          }
          if (event.key === "Escape") {
            event.preventDefault();
            controller.setQuery("");
          }
        }}
      />
      <span className="pmp-search-count">{controller.derived.matchIds.length}</span>
      <button type="button" disabled={controller.derived.matchIds.length === 0} aria-label="Previous search result" onClick={() => controller.moveSearch(-1)}>↑</button>
      <button type="button" disabled={controller.derived.matchIds.length === 0} aria-label="Next search result" onClick={() => controller.moveSearch(1)}>↓</button>
    </div>
  );
}

function ScaleControl({ controller }: { controller: DemoController }) {
  const scale = Math.round(controller.derived.effectiveScale * 100);
  return (
    <div className="pmp-scale" role="group" aria-label="Map scale">
      <button type="button" disabled={controller.state.manualScale <= 0.8} aria-label="Zoom out" onClick={() => controller.setScale(controller.state.manualScale - 0.1)}>−</button>
      <button type="button" aria-label="Actual size" onClick={() => controller.setScale(1)}>{scale}%</button>
      <button type="button" disabled={controller.state.manualScale >= 1.2} aria-label="Zoom in" onClick={() => controller.setScale(controller.state.manualScale + 0.1)}>+</button>
      <button type="button" className={controller.state.fitWidth ? "is-active" : ""} aria-pressed={controller.state.fitWidth} onClick={controller.toggleFit}>Fit</button>
    </div>
  );
}

function PathRibbon({ controller }: { controller: DemoController }) {
  const path = ancestorPath(controller.artifact, controller.state.selectedNodeId);
  const tokens = path.length <= 5
    ? path
    : [path[0], null, ...path.slice(-3)];
  return (
    <nav className="pmp-path" aria-label="Captured operator path">
      <span>Captured path</span>
      {tokens.map((node, index) => node ? (
        <button type="button" key={node.id} onClick={() => controller.selectNode(node.id)}>
          {node.nativeKind}
        </button>
      ) : (
        <i key={`gap-${index}`} aria-label={`${path.length - 4} omitted operators`}>… {path.length - 4} …</i>
      ))}
    </nav>
  );
}

function VirtualOperatorSurface({
  controller,
  appearance,
}: {
  controller: DemoController;
  appearance: "ledger" | "scene" | "cards";
}) {
  const viewportRef = useObservedViewport(controller.setViewport);

  useEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport) return;
    if (Math.abs(viewport.scrollTop - controller.derived.clampedScrollTop) >= 1) {
      viewport.scrollTop = controller.derived.clampedScrollTop;
    }
  }, [controller.artifact.id, controller.derived.clampedScrollTop, viewportRef]);

  return (
    <div
      ref={viewportRef}
      className={`pmp-operator-surface is-${appearance}`}
      role="tree"
      tabIndex={0}
      aria-label={`${controller.artifact.phase} captured operator map`}
      aria-activedescendant={`prototype-plan-node-${controller.state.selectedNodeId}`}
      data-map-surface
      onScroll={(event) => controller.setScrollTop(event.currentTarget.scrollTop)}
      onKeyDown={(event) => handleMapKeyDown(event, controller)}
    >
      <div className="pmp-virtual-space" style={{ height: controller.derived.contentHeight }}>
        {controller.derived.rendered.map(({ node, index }) => (
          <OperatorRow
            key={node.id}
            node={node}
            index={index}
            appearance={appearance}
            controller={controller}
          />
        ))}
      </div>
      <div className="pmp-window-readout" aria-hidden="true">
        DOM {controller.derived.rendered.length} · window {controller.derived.start + 1}–{controller.derived.end} · captured {controller.artifact.nodes.length}
      </div>
    </div>
  );
}

function OperatorRow({
  node,
  index,
  appearance,
  controller,
}: {
  node: DemoNode;
  index: number;
  appearance: "ledger" | "scene" | "cards";
  controller: DemoController;
}) {
  const selected = node.id === controller.state.selectedNodeId;
  const matched = controller.derived.matchIds.includes(node.id);
  const collapsed = controller.state.collapsedNodeIds.includes(node.id);
  const top = index * controller.derived.rowHeight;
  const style = {
    "--row-top": `${top}px`,
    "--row-height": `${controller.derived.rowHeight}px`,
    "--node-depth": node.depth,
    "--node-indent": `${Math.round(node.depth * 18 * controller.derived.effectiveScale)}px`,
    "--map-scale": controller.derived.effectiveScale,
  } as CSSProperties;
  return (
    <div
      id={`prototype-plan-node-${node.id}`}
      className={`pmp-operator-row is-${appearance}${selected ? " is-selected" : ""}${matched ? " is-match" : ""}`}
      style={style}
      role="treeitem"
      aria-level={node.depth + 1}
      aria-selected={selected}
      aria-expanded={node.childIds.length > 0 ? !collapsed : undefined}
      onClick={() => controller.selectNode(node.id)}
    >
      <span className="pmp-connector-rail" aria-hidden="true"><i /><b /></span>
      <button
        type="button"
        className="pmp-fold-button"
        disabled={node.childIds.length === 0}
        aria-label={collapsed ? `Expand ${node.nativeKind}` : `Collapse ${node.nativeKind}`}
        onClick={(event) => {
          event.stopPropagation();
          controller.toggleNode(node.id);
        }}
      >{node.childIds.length === 0 ? "·" : collapsed ? "›" : "⌄"}</button>
      <span className="pmp-operator-kind">{node.nativeKind}</span>
      <span className="pmp-operator-label">{node.nativeLabel}</span>
      <span className="pmp-operator-metric" title={`${node.metricName}: ${node.metricValue} ${node.metricUnit}`}>
        {shortMetric(node)}
      </span>
      {collapsed ? <small className="pmp-hidden-count">+{node.descendantCount}</small> : null}
    </div>
  );
}

function FocusLensScene({ controller }: { controller: DemoController }) {
  const selected = controller.artifact.byId.get(controller.state.selectedNodeId)
    ?? controller.artifact.nodes[0];
  const parents = ancestorPath(controller.artifact, selected.id).slice(-4, -1);
  const children = selected.childIds
    .map((id) => controller.artifact.byId.get(id))
    .filter((node): node is DemoNode => Boolean(node))
    .slice(0, 5);
  const renderedCount = parents.length + 1 + children.length;
  return (
    <section
      className="pmp-focus-scene"
      tabIndex={0}
      data-map-surface
      aria-label="Bounded focus-lens representation"
      onKeyDown={(event) => handleMapKeyDown(event, controller)}
    >
      <header>
        <span>FOCUS-LENS REPRESENTATION</span>
        <small>{renderedCount} scene nodes · selected neighborhood only</small>
      </header>
      <div className="pmp-focus-graph">
        <div className="pmp-focus-column is-parents">
          <span>Captured parents</span>
          {parents.map((node) => <FocusNode key={node.id} node={node} onSelect={controller.selectNode} />)}
        </div>
        <div className="pmp-focus-center">
          <span>Selected</span>
          <FocusNode node={selected} selected onSelect={controller.selectNode} />
          <small>Scale {Math.round(controller.derived.effectiveScale * 100)}% · semantic anchor {selected.id.split(":").at(-1)}</small>
        </div>
        <div className="pmp-focus-column is-inputs">
          <span>Captured inputs</span>
          {children.length > 0
            ? children.map((node) => <FocusNode key={node.id} node={node} onSelect={controller.selectNode} />)
            : <em>No captured inputs</em>}
        </div>
      </div>
      <div className="pmp-focus-actions">
        <SearchControl controller={controller} />
        <ScaleControl controller={controller} />
      </div>
    </section>
  );
}

function FocusNode({
  node,
  selected = false,
  onSelect,
}: {
  node: DemoNode;
  selected?: boolean;
  onSelect(nodeId: string): void;
}) {
  return (
    <button type="button" className={`pmp-focus-node${selected ? " is-selected" : ""}`} onClick={() => onSelect(node.id)}>
      <span>{node.nativeKind}</span>
      <strong>{node.nativeLabel}</strong>
      <small>{shortMetric(node)}</small>
    </button>
  );
}

function TopologyFieldScene({ controller }: { controller: DemoController }) {
  const selectedIndex = Math.max(0, controller.artifact.nodes.findIndex((node) => node.id === controller.state.selectedNodeId));
  const start = Math.max(0, Math.min(controller.artifact.nodes.length - 24, selectedIndex - 8));
  const nodes = controller.artifact.nodes.slice(start, start + 24);
  return (
    <section
      className="pmp-topology-field"
      tabIndex={0}
      data-map-surface
      aria-label="Bounded topology field representation"
      onKeyDown={(event) => handleMapKeyDown(event, controller)}
    >
      <header>
        <span>TOPOLOGY REPRESENTATION · CAPTURED EDGES ONLY</span>
        <small>24 scene nodes / {controller.artifact.nodes.length} captured</small>
      </header>
      <div className="pmp-topology-grid">
        {nodes.map((node) => (
          <button
            type="button"
            key={node.id}
            className={`${node.id === controller.state.selectedNodeId ? "is-selected" : ""}${controller.derived.matchIds.includes(node.id) ? " is-match" : ""}`}
            style={{ "--field-depth": node.depth } as CSSProperties}
            onClick={() => controller.selectNode(node.id)}
          >
            <i aria-hidden="true" />
            <span>{node.nativeKind}</span>
            <small>{shortMetric(node)}</small>
          </button>
        ))}
      </div>
      <div className="pmp-topology-controls"><SearchControl controller={controller} /><ScaleControl controller={controller} /></div>
    </section>
  );
}

function FocusSpineSurface({ controller }: { controller: DemoController }) {
  const viewportRef = useObservedViewport(controller.setViewport);
  const selected = controller.artifact.byId.get(controller.state.selectedNodeId)
    ?? controller.artifact.nodes[0];
  const path = ancestorPath(controller.artifact, selected.id);
  const visiblePath = path.length <= 5 ? path : [path[0], ...path.slice(-4)];
  const parent = selected.parentId ? controller.artifact.byId.get(selected.parentId) : null;
  const siblings = parent
    ? parent.childIds
        .filter((id) => id !== selected.id)
        .map((id) => controller.artifact.byId.get(id))
        .filter((node): node is DemoNode => Boolean(node))
        .slice(0, 5)
    : [];
  const inputs = selected.childIds
    .map((id) => controller.artifact.byId.get(id))
    .filter((node): node is DemoNode => Boolean(node))
    .slice(0, 5);

  return (
    <section
      ref={viewportRef}
      className="pmp-focus-spine"
      tabIndex={0}
      data-map-surface
      aria-label="Focus Spine captured operator navigator"
      onKeyDown={(event) => handleMapKeyDown(event, controller)}
    >
      <header>
        <div>
          <span>FOCUS SPINE · BOUNDED CONTEXT</span>
          <strong>{controller.artifact.completeness === "truncated" ? "Captured Projection · truncated" : "Captured Projection · complete"}</strong>
        </div>
        <ScaleControl controller={controller} />
      </header>

      <div className="pmp-spine-stage">
        <BranchShelf title="Siblings" nodes={siblings} controller={controller} side="left" />
        <div className="pmp-spine-column">
          {path.length > visiblePath.length ? <span className="pmp-spine-gap">… {path.length - visiblePath.length} captured ancestors …</span> : null}
          {visiblePath.slice(0, -1).map((node) => (
            <button type="button" key={node.id} onClick={() => controller.selectNode(node.id)}>
              <span>{node.nativeKind}</span>
              <small>{shortNodeId(node.id)}</small>
            </button>
          ))}
          <FocusNode node={selected} selected onSelect={controller.selectNode} />
          <small className="pmp-semantic-anchor">restoration anchor · {shortNodeId(selected.id)} @ viewport center</small>
        </div>
        <BranchShelf title="Captured inputs" nodes={inputs} controller={controller} side="right" />
      </div>

      <CapturedOrderRibbon controller={controller} />
    </section>
  );
}

function BranchShelf({
  title,
  nodes,
  controller,
  side,
}: {
  title: string;
  nodes: DemoNode[];
  controller: DemoController;
  side: "left" | "right";
}) {
  return (
    <aside className={`pmp-branch-shelf is-${side}`}>
      <span>{title}</span>
      {nodes.length > 0 ? nodes.map((node) => (
        <button type="button" key={node.id} onClick={() => controller.selectNode(node.id)}>
          <i aria-hidden="true" />
          <strong>{node.nativeKind}</strong>
          <small>{node.nativeLabel}</small>
        </button>
      )) : <em>No captured operators</em>}
    </aside>
  );
}

function CapturedOrderRibbon({ controller }: { controller: DemoController }) {
  const nodes = controller.derived.visibleNodes;
  const binCount = Math.min(64, nodes.length);
  const selectedIndex = Math.max(0, controller.derived.selectedIndex);
  const matchSet = new Set(controller.derived.matchIds);
  return (
    <div className="pmp-order-ribbon">
      <header>
        <span>Captured display order · not topology</span>
        <small>{selectedIndex + 1} / {nodes.length} visible · {binCount} bounded markers</small>
      </header>
      <div role="group" aria-label="Captured display order navigator">
        {Array.from({ length: binCount }, (_, binIndex) => {
          const index = Math.min(nodes.length - 1, Math.floor((binIndex / Math.max(1, binCount - 1)) * (nodes.length - 1)));
          const node = nodes[index];
          const selected = Math.abs(index - selectedIndex) <= Math.max(0, Math.floor(nodes.length / Math.max(1, binCount)) / 2);
          return (
            <button
              type="button"
              key={`${node.id}-${binIndex}`}
              className={`${selected ? "is-selected" : ""}${matchSet.has(node.id) ? " is-match" : ""}`}
              aria-label={`Go to captured operator ${index + 1}, ${node.nativeKind}`}
              onClick={() => controller.selectNode(node.id)}
            />
          );
        })}
      </div>
    </div>
  );
}

function OverviewRail({ controller }: { controller: DemoController }) {
  const selectedRatio = controller.derived.visibleNodes.length <= 1
    ? 0
    : Math.max(0, controller.derived.selectedIndex) / (controller.derived.visibleNodes.length - 1);
  const viewportRatio = controller.derived.contentHeight <= 0
    ? 0
    : controller.derived.clampedScrollTop / controller.derived.contentHeight;
  return (
    <aside className="pmp-overview" aria-label="Bounded Map overview">
      <span className="pmp-overview-viewport" style={{ top: `${viewportRatio * 100}%` }} />
      {controller.derived.matchIds.slice(0, 64).map((id) => {
        const index = controller.derived.visibleNodes.findIndex((node) => node.id === id);
        if (index < 0) return null;
        return <i key={id} style={{ top: `${(index / Math.max(1, controller.derived.visibleNodes.length - 1)) * 100}%` }} />;
      })}
      <b style={{ top: `${selectedRatio * 100}%` }} />
    </aside>
  );
}

function PlanInspector({ controller, onRaw }: { controller: DemoController; onRaw(): void }) {
  const selected = controller.artifact.byId.get(controller.state.selectedNodeId);
  return (
    <aside className="pmp-inspector">
      <header>
        <span>OPERATOR INSPECTOR</span>
        <small>Artifact-local Projection Node Reference</small>
      </header>
      {selected ? (
        <>
          <div className="pmp-inspector-identity">
            <span>{selected.nativeKind}</span>
            <h2>{selected.nativeLabel}</h2>
            <code>{selected.id}</code>
          </div>
          <dl>
            <dt>Artifact</dt><dd>{controller.artifact.id}</dd>
            <dt>Projection</dt><dd>{controller.artifact.projectionSchema}</dd>
            <dt>Captured depth</dt><dd>{selected.depth}</dd>
            <dt>Captured inputs</dt><dd>{selected.childIds.length}</dd>
            <dt>Metric name</dt><dd>{selected.metricName}</dd>
            <dt>Exact value</dt><dd><code>{selected.metricValue}</code></dd>
            <dt>Unit</dt><dd>{selected.metricUnit}</dd>
          </dl>
          <p>Presentation may compact this observation. The exact captured string remains evidence.</p>
        </>
      ) : <p>No valid selection in this Artifact.</p>}
      <button type="button" onClick={onRaw}>Open authoritative Raw</button>
    </aside>
  );
}

function RawEvidence({ artifact, onReturn }: { artifact: DemoArtifact; onReturn(): void }) {
  return (
    <section className="pmp-raw">
      <header>
        <div><span>AUTHORITATIVE RAW · MOCK FIXTURE</span><h2>{artifact.phase}</h2></div>
        <button type="button" onClick={onReturn}>Return to derived Map</button>
      </header>
      <pre>{artifact.raw}</pre>
      <p>The prototype never parses this text to reconstruct nodes, edges, identity, or metrics.</p>
    </section>
  );
}

function InterfaceCard({ title, lines, note }: { title: string; lines: string[]; note: string }) {
  return (
    <section className="pmp-interface-card">
      <span>{title}</span>
      <pre>{lines.join("\n")}</pre>
      <p>{note}</p>
    </section>
  );
}

function StatePanel({ controller, compact = false }: { controller: DemoController; compact?: boolean }) {
  const state = {
    scope: {
      artifactId: controller.artifact.id,
      projection: controller.artifact.projectionSchema,
      completeness: controller.artifact.completeness,
    },
    interaction: {
      ...controller.state,
      effectiveScale: controller.derived.effectiveScale,
      clampedScrollTop: controller.derived.clampedScrollTop,
    },
    derived: {
      capturedNodes: controller.artifact.nodes.length,
      visibleNodes: controller.derived.visibleNodes.length,
      matches: controller.derived.matchIds.length,
      hiddenMatches: controller.derived.hiddenMatchCount,
      renderWindow: [controller.derived.start, controller.derived.end],
      mountedRows: controller.derived.rendered.length,
    },
  };
  return (
    <details className={`pmp-state-panel${compact ? " is-compact" : ""}`} open={!compact}>
      <summary>Relevant state · {controller.state.lastIntent}</summary>
      <pre>{JSON.stringify(state, null, 2)}</pre>
    </details>
  );
}

function useDemoPlanMapController() {
  const [activeArtifactId, setActiveArtifactId] = useState<ArtifactId>(artifactOrder[0]);
  const [states, setStates] = useState<Record<ArtifactId, ArtifactMapState>>(() => ({
    "logical.optimized.mock": initialMapState(artifacts["logical.optimized.mock"]),
    "physical.executed.mock": initialMapState(artifacts["physical.executed.mock"]),
  }));
  const artifact = artifacts[activeArtifactId];
  const state = states[activeArtifactId];
  const derived = useMemo(() => deriveMap(artifact, state), [artifact, state]);

  const updateActive = useCallback((update: (current: ArtifactMapState) => ArtifactMapState) => {
    setStates((current) => ({
      ...current,
      [activeArtifactId]: update(current[activeArtifactId]),
    }));
  }, [activeArtifactId]);

  const selectNode = useCallback((nodeId: string) => {
    if (!artifact.byId.has(nodeId)) return;
    updateActive((current) => {
      const collapsed = new Set(current.collapsedNodeIds);
      for (const node of ancestorPath(artifact, nodeId)) collapsed.delete(node.id);
      return {
        ...current,
        collapsedNodeIds: [...collapsed],
        selectedNodeId: nodeId,
        lastIntent: `select(${shortNodeId(nodeId)})`,
      };
    });
  }, [artifact, updateActive]);

  const toggleNode = useCallback((nodeId: string) => {
    const node = artifact.byId.get(nodeId);
    if (!node || node.childIds.length === 0) return;
    updateActive((current) => {
      const collapsed = new Set(current.collapsedNodeIds);
      const shouldCollapse = !collapsed.has(nodeId);
      if (shouldCollapse) collapsed.add(nodeId);
      else collapsed.delete(nodeId);
      const selectedNodeId = shouldCollapse && isAncestorOf(artifact, nodeId, current.selectedNodeId)
        ? nodeId
        : current.selectedNodeId;
      return {
        ...current,
        collapsedNodeIds: [...collapsed],
        selectedNodeId,
        lastIntent: `${shouldCollapse ? "collapse" : "expand"}(${shortNodeId(nodeId)})`,
      };
    });
  }, [artifact, updateActive]);

  const collapseAll = useCallback(() => {
    const collapsedNodeIds = artifact.nodes
      .filter((node) => node.childIds.length > 0)
      .map((node) => node.id);
    updateActive((current) => ({
      ...current,
      collapsedNodeIds,
      selectedNodeId: artifact.nodes[0].id,
      scrollTop: 0,
      lastIntent: "collapseAll",
    }));
  }, [artifact, updateActive]);

  const expandAll = useCallback(() => {
    updateActive((current) => ({
      ...current,
      collapsedNodeIds: [],
      lastIntent: "expandAll",
    }));
  }, [updateActive]);

  const setQuery = useCallback((query: string) => {
    updateActive((current) => ({
      ...current,
      query,
      activeMatchIndex: -1,
      lastIntent: `setSearch(${JSON.stringify(query)})`,
    }));
  }, [updateActive]);

  const moveSearch = useCallback((direction: 1 | -1) => {
    if (derived.matchIds.length === 0) return;
    const nextIndex = state.activeMatchIndex < 0
      ? direction > 0 ? 0 : derived.matchIds.length - 1
      : (state.activeMatchIndex + direction + derived.matchIds.length) % derived.matchIds.length;
    const nodeId = derived.matchIds[nextIndex];
    updateActive((current) => {
      const collapsed = new Set(current.collapsedNodeIds);
      for (const node of ancestorPath(artifact, nodeId)) collapsed.delete(node.id);
      const nextState = {
        ...current,
        collapsedNodeIds: [...collapsed],
        selectedNodeId: nodeId,
        activeMatchIndex: nextIndex,
        lastIntent: `moveSearch(${direction})`,
      };
      const nextDerived = deriveMap(artifact, nextState);
      const index = nextDerived.visibleNodes.findIndex((node) => node.id === nodeId);
      return {
        ...nextState,
        scrollTop: centeredScroll(index, nextDerived.rowHeight, current.viewport.height, nextDerived.contentHeight),
      };
    });
  }, [artifact, derived.matchIds, state.activeMatchIndex, updateActive]);

  const moveSelection = useCallback((direction: "up" | "down" | "parent" | "child" | "home" | "end" | "pageUp" | "pageDown") => {
    if (derived.visibleNodes.length === 0) return;
    const currentIndex = derived.selectedIndex >= 0 ? derived.selectedIndex : 0;
    const currentNode = derived.visibleNodes[currentIndex];
    let nextIndex = currentIndex;
    if (direction === "up") nextIndex = Math.max(0, currentIndex - 1);
    if (direction === "down") nextIndex = Math.min(derived.visibleNodes.length - 1, currentIndex + 1);
    if (direction === "home") nextIndex = 0;
    if (direction === "end") nextIndex = derived.visibleNodes.length - 1;
    if (direction === "pageUp") nextIndex = Math.max(0, currentIndex - Math.max(1, Math.floor(state.viewport.height / derived.rowHeight)));
    if (direction === "pageDown") nextIndex = Math.min(derived.visibleNodes.length - 1, currentIndex + Math.max(1, Math.floor(state.viewport.height / derived.rowHeight)));
    if (direction === "parent" && currentNode.parentId) {
      const parentIndex = derived.visibleNodes.findIndex((node) => node.id === currentNode.parentId);
      if (parentIndex >= 0) nextIndex = parentIndex;
    }
    if (direction === "child" && currentNode.childIds.length > 0) {
      if (state.collapsedNodeIds.includes(currentNode.id)) {
        toggleNode(currentNode.id);
        return;
      }
      const childIndex = derived.visibleNodes.findIndex((node) => node.parentId === currentNode.id);
      if (childIndex >= 0) nextIndex = childIndex;
    }
    const node = derived.visibleNodes[nextIndex];
    if (!node || node.id === currentNode.id) return;
    updateActive((current) => ({
      ...current,
      selectedNodeId: node.id,
      scrollTop: revealRowScroll(nextIndex, derived.rowHeight, current.viewport.height, current.scrollTop),
      lastIntent: `moveSelection(${direction})`,
    }));
  }, [derived, state.collapsedNodeIds, state.viewport.height, toggleNode, updateActive]);

  const setScale = useCallback((scale: number) => {
    updateActive((current) => ({
      ...current,
      manualScale: roundScale(clamp(scale, 0.8, 1.2)),
      fitWidth: false,
      lastIntent: `setScale(${Math.round(scale * 100)}%)`,
    }));
  }, [updateActive]);

  const toggleFit = useCallback(() => {
    updateActive((current) => ({
      ...current,
      fitWidth: !current.fitWidth,
      lastIntent: `setFitWidth(${!current.fitWidth})`,
    }));
  }, [updateActive]);

  const setScrollTop = useCallback((scrollTop: number) => {
    updateActive((current) => Math.abs(current.scrollTop - scrollTop) < 1
      ? current
      : { ...current, scrollTop, lastIntent: `viewportScrolled(${Math.round(scrollTop)})` });
  }, [updateActive]);

  const setViewport = useCallback((viewport: ViewportSize) => {
    updateActive((current) => current.viewport.width === viewport.width && current.viewport.height === viewport.height
      ? current
      : { ...current, viewport, lastIntent: `viewportChanged(${viewport.width}×${viewport.height})` });
  }, [updateActive]);

  const noteIntent = useCallback((lastIntent: string) => {
    updateActive((current) => ({ ...current, lastIntent }));
  }, [updateActive]);

  const resetActive = useCallback(() => {
    setStates((current) => ({
      ...current,
      [activeArtifactId]: initialMapState(artifact),
    }));
  }, [activeArtifactId, artifact]);

  const switchArtifact = useCallback((artifactId: ArtifactId) => {
    setActiveArtifactId(artifactId);
  }, []);

  return {
    artifact,
    state,
    derived,
    selectNode,
    toggleNode,
    collapseAll,
    expandAll,
    setQuery,
    moveSearch,
    moveSelection,
    setScale,
    toggleFit,
    setScrollTop,
    setViewport,
    noteIntent,
    resetActive,
    switchArtifact,
  };
}

type DemoController = ReturnType<typeof useDemoPlanMapController>;

function deriveMap(artifact: DemoArtifact, state: ArtifactMapState): DerivedMap {
  const collapsed = new Set(state.collapsedNodeIds);
  const hidden = new Set<string>();
  const visibleNodes: DemoNode[] = [];
  const query = state.query.trim().toLowerCase();
  const matchIds = query
    ? artifact.nodes
        .filter((node) => `${node.nativeKind} ${node.nativeLabel}`.toLowerCase().includes(query))
        .map((node) => node.id)
    : [];
  const matchSet = new Set(matchIds);
  let hiddenMatchCount = 0;

  for (const node of artifact.nodes) {
    const isHidden = node.parentId
      ? hidden.has(node.parentId) || collapsed.has(node.parentId)
      : false;
    if (isHidden) {
      hidden.add(node.id);
      if (matchSet.has(node.id)) hiddenMatchCount += 1;
    } else {
      visibleNodes.push(node);
    }
  }

  const maxDepth = Math.max(0, ...visibleNodes.map((node) => node.depth));
  const availableWidth = Math.max(280, state.viewport.width - 52);
  const fitScale = clamp(availableWidth / (430 + maxDepth * 22), 0.8, 1.2);
  const effectiveScale = state.fitWidth ? fitScale : state.manualScale;
  const rowHeight = Math.round(54 * effectiveScale);
  const contentHeight = visibleNodes.length * rowHeight;
  const maxScrollTop = Math.max(0, contentHeight - state.viewport.height);
  const clampedScrollTop = clamp(state.scrollTop, 0, maxScrollTop);
  const firstVisible = Math.floor(clampedScrollTop / rowHeight);
  const visibleCount = Math.max(1, Math.ceil(state.viewport.height / rowHeight));
  const start = Math.max(0, firstVisible - 5);
  const end = Math.min(visibleNodes.length, firstVisible + visibleCount + 5);
  const selectedIndex = visibleNodes.findIndex((node) => node.id === state.selectedNodeId);
  const indexes = new Set(Array.from({ length: end - start }, (_, index) => start + index));
  if (selectedIndex >= 0) indexes.add(selectedIndex);
  const rendered = [...indexes]
    .sort((left, right) => left - right)
    .flatMap((index) => {
      const node = visibleNodes[index];
      return node ? [{ node, index }] : [];
    });

  return {
    visibleNodes,
    matchIds,
    hiddenMatchCount,
    selectedIndex,
    effectiveScale,
    rowHeight,
    contentHeight,
    clampedScrollTop,
    start,
    end,
    rendered,
    maxDepth,
  };
}

function useObservedViewport(onViewport: (viewport: ViewportSize) => void) {
  const ref = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    const update = () => onViewport({
      width: Math.max(1, Math.round(element.clientWidth)),
      height: Math.max(1, Math.round(element.clientHeight)),
    });
    update();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, [onViewport]);
  return ref;
}

function handleMapKeyDown(event: ReactKeyboardEvent<HTMLElement>, controller: DemoController) {
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "f") {
    event.preventDefault();
    event.currentTarget.closest("article")?.querySelector<HTMLInputElement>('input[type="search"]')?.focus();
    return;
  }
  if (event.key === "/" && !event.metaKey && !event.ctrlKey && !event.altKey) {
    event.preventDefault();
    event.currentTarget.closest("article")?.querySelector<HTMLInputElement>('input[type="search"]')?.focus();
    return;
  }
  const directions: Partial<Record<string, Parameters<DemoController["moveSelection"]>[0]>> = {
    ArrowUp: "up",
    ArrowDown: "down",
    ArrowLeft: "parent",
    ArrowRight: "child",
    Home: "home",
    End: "end",
    PageUp: "pageUp",
    PageDown: "pageDown",
  };
  const direction = directions[event.key];
  if (!direction) return;
  event.preventDefault();
  event.stopPropagation();
  controller.moveSelection(direction);
}

function buildArtifact({
  id,
  phase,
  name,
  nodeCount,
  completeness,
  seed,
}: {
  id: ArtifactId;
  phase: string;
  name: string;
  nodeCount: number;
  completeness: DemoArtifact["completeness"];
  seed: number;
}): DemoArtifact {
  const kinds = phase.startsWith("Executed")
    ? ["SortExec", "ProjectionExec", "HashAggregateExec", "CoalesceBatchesExec", "FilterExec", "DataSourceExec", "RepartitionExec", "HashJoinExec"]
    : ["Sort", "Projection", "Aggregate", "Filter", "TableScan", "SubqueryAlias", "Join", "Repartition"];
  const labels = [
    "revenue by region",
    "customer_id, order_total, event_time",
    "region = 'APAC'",
    "data · orders_2025.parquet",
    "hash partitioning by customer_id",
    "partial aggregate",
    "final projection",
    "captured native operator",
  ];
  const draft = Array.from({ length: nodeCount }, (_, index) => {
    const parentIndex = index === 0 ? null : Math.floor((index - 1) / 3);
    const parent = parentIndex === null ? null : parentIndex;
    const depth = parent === null ? 0 : Math.floor(Math.log(index * 2 + 1) / Math.log(3));
    const metricUnits: DemoNode["metricUnit"][] = ["nanoseconds", "rows", "bytes"];
    const metricUnit = metricUnits[(index + seed) % metricUnits.length];
    const metricName = metricUnit === "nanoseconds" ? "elapsed_compute" : metricUnit === "rows" ? "output_rows" : "bytes_scanned";
    const metricValue = metricUnit === "nanoseconds"
      ? String(9_871_221n * BigInt(index + seed + 1))
      : metricUnit === "rows"
        ? String(1_024n * BigInt(index + seed + 3))
        : String(65_536n * BigInt(index + seed + 5));
    return {
      id: `${id}:node:${index}`,
      parentId: parent === null ? null : `${id}:node:${parent}`,
      childIds: [] as string[],
      depth,
      descendantCount: 0,
      nativeKind: kinds[(index + seed) % kinds.length],
      nativeLabel: `${labels[(index * 5 + seed) % labels.length]} · partition ${index % 16}`,
      metricName,
      metricValue,
      metricUnit,
    };
  });
  const childIds = new Map<string, string[]>();
  for (const node of draft) {
    if (!node.parentId) continue;
    childIds.set(node.parentId, [...(childIds.get(node.parentId) ?? []), node.id]);
  }
  const descendants = new Map<string, number>();
  for (let index = draft.length - 1; index >= 0; index -= 1) {
    const node = draft[index];
    const count = (childIds.get(node.id) ?? []).reduce(
      (total, childId) => total + 1 + (descendants.get(childId) ?? 0),
      0,
    );
    descendants.set(node.id, count);
  }
  const nodes = draft.map((node) => ({
    ...node,
    childIds: childIds.get(node.id) ?? [],
    descendantCount: descendants.get(node.id) ?? 0,
  }));
  const rawLines = nodes.slice(0, 64).map((node) => (
    `${"  ".repeat(Math.min(node.depth, 10))}${node.nativeKind}: ${node.nativeLabel}`
  ));
  if (nodes.length > rawLines.length) {
    rawLines.push(`-- MOCK fixture display omitted ${nodes.length - rawLines.length} captured lines --`);
  }
  const raw = [
    `-- ${phase} · authoritative native text in this MOCK fixture --`,
    ...rawLines,
    `-- Projection completeness: ${completeness}; Map is derived and replaceable --`,
  ].join("\n");
  return {
    id,
    phase,
    name,
    completeness,
    projectionSchema: "prisena.operator-graph@1",
    nodes,
    byId: new Map(nodes.map((node) => [node.id, node])),
    raw,
  };
}

function initialMapState(artifact: DemoArtifact): ArtifactMapState {
  return {
    query: "",
    collapsedNodeIds: [],
    selectedNodeId: artifact.nodes[0].id,
    activeMatchIndex: -1,
    manualScale: 1,
    fitWidth: false,
    scrollTop: 0,
    viewport: { width: 920, height: 440 },
    lastIntent: "initialize",
  };
}

function ancestorPath(artifact: DemoArtifact, nodeId: string) {
  const path: DemoNode[] = [];
  const visited = new Set<string>();
  let current = artifact.byId.get(nodeId);
  while (current && !visited.has(current.id)) {
    visited.add(current.id);
    path.unshift(current);
    current = current.parentId ? artifact.byId.get(current.parentId) : undefined;
  }
  return path;
}

function isAncestorOf(artifact: DemoArtifact, ancestorId: string, nodeId: string) {
  return ancestorPath(artifact, nodeId).some((node) => node.id === ancestorId && node.id !== nodeId);
}

function centeredScroll(index: number, rowHeight: number, viewportHeight: number, contentHeight: number) {
  if (index < 0) return 0;
  return clamp(index * rowHeight - (viewportHeight - rowHeight) / 2, 0, Math.max(0, contentHeight - viewportHeight));
}

function revealRowScroll(index: number, rowHeight: number, viewportHeight: number, scrollTop: number) {
  const top = index * rowHeight;
  const bottom = top + rowHeight;
  if (top < scrollTop) return top;
  if (bottom > scrollTop + viewportHeight) return bottom - viewportHeight;
  return scrollTop;
}

function shortMetric(node: DemoNode) {
  if (node.metricUnit === "nanoseconds") {
    const milliseconds = Number(BigInt(node.metricValue) / 1_000_000n);
    return `${milliseconds.toLocaleString("en-US")} ms`;
  }
  if (node.metricUnit === "bytes") {
    return `${Math.round(Number(BigInt(node.metricValue) / 1_024n)).toLocaleString("en-US")} KiB`;
  }
  return `${BigInt(node.metricValue).toLocaleString("en-US")} rows`;
}

function shortNodeId(nodeId: string) {
  return nodeId.split(":").slice(-2).join(":");
}

function readVariant(): VariantKey {
  const value = new URLSearchParams(window.location.search).get("variant")?.toUpperCase();
  return variants.some((variant) => variant.key === value) ? value as VariantKey : "A";
}

function isInteractiveTarget(target: EventTarget | null) {
  return target instanceof HTMLElement && Boolean(
    target.closest("input, textarea, select, button, [contenteditable='true'], [data-map-surface]"),
  );
}

function capitalize(value: string) {
  return value.charAt(0).toUpperCase() + value.slice(1);
}

function roundScale(value: number) {
  return Math.round(value * 10) / 10;
}

function clamp(value: number, minimum: number, maximum: number) {
  return Math.min(maximum, Math.max(minimum, value));
}
