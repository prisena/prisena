/// <reference types="vite/client" />

// PROTOTYPE / THROWAWAY. What should a target's "quick look" be — one picture
// of its whole structure with its load carried by colour?
//
// Round one (2026-09-02) compared four pictures on the Paimon Overview page:
// A Treemap, B Heat matrix, C Icicle, D Heat ledger. The owner chose C.
// Round two grew C to very large tables, continuous palettes, and all four
// table formats. Round three extends the same picture to the four single-file
// formats — Parquet, ORC, Avro and CSV — so one grammar covers every target
// kind Prisena opens. A, B and D stay reachable, Paimon-only, as the record of
// what was compared.
//
// `?variant=A|B|C|D` switches; C carries a family switch (table / file
// formats), a tab strip of four targets, and a size switch (fixture,
// production, huge). Everything renders inside Prisena's production Workbench
// frame and Account Grid. Browser Mock only: no native bridge, decoder,
// source, or remote request.

import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useI18n } from "../../src/i18n";
import { mockOverview, mockPaimonOverview } from "../../src/mockData";
import {
  mockAvroOverview,
  mockCsvOverview,
  mockOrcOverview,
} from "../../src/api/formatBrowserFixtures";
import { mockIcebergOverview } from "../../src/api/icebergBrowserFixtures";
import { mockDeltaOverview } from "../../src/api/deltaBrowserFixtures";
import { mockHudiOverview } from "../../src/api/hudiBrowserFixtures";
import type { FileOverview, PaimonField, PaimonTableOverview } from "../../src/types";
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
import { WorkbenchIcon, type WorkbenchIconName } from "../../src/components/primitives/WorkbenchIcon";
import { TargetHeader } from "../../src/components/primitives/TargetHeader";
import { AccountCard } from "../../src/components/primitives/AccountCard";
import { AccountBoundary, AccountGridPage, AccountSubjectBar } from "../../src/components/primitives/AccountGridPage";
import { AccountFacts } from "../../src/components/primitives/StructureLedger";
import type { AccountClaim, AccountCoverage } from "../../src/components/primitives/accountEvidence";
import type { EvidenceRow } from "../../src/components/primitives/structureEvidence";
import { paimonTableClaims } from "../../src/components/paimon/PaimonStructureViews";
import { PrototypeSwitcher, type PrototypeVariant } from "../PrototypeSwitcher";
import {
  QUICK_LOOK_CASES,
  manifestsOf,
  type LoadMetric,
  type LoadScale,
  type QuickLookCase,
} from "./quickLookModel";
import type { QuickLookControls } from "./quickLookShared";
import {
  LAKE_SIZES,
  countDescendants,
  type LakeSize,
  type LakeTable,
  type TargetFamily,
  type TargetKind,
} from "./lakeModel";
import {
  FAMILIES,
  TARGETS,
  quickLookTarget,
  targetEntry,
  targetsInFamily,
} from "./quickLookTargets";
import type { PaletteKey } from "./lakePalettes";
import { Segmented } from "./quickLookShared";
import { VariantTreemap } from "./VariantTreemap";
import { LakeMatrix } from "./LakeMatrix";
import { LakeIcicle, type LakeControls, type LakeScope } from "./LakeIcicle";
import { VariantLedger } from "./VariantLedger";
import { LinkedOutline } from "./LinkedOutline";
import { ChildrenLedger, layerPage } from "./linkedLayerPages";
import { matrixSourceFor } from "./matrixModel";
import {
  crumbLabel,
  crumbToneClass,
  readRoute,
  routeNodes,
  subjectIcon,
  writeRoute,
  type RoutePath,
} from "./linkedRoute";

type VariantKey = "A" | "B" | "C" | "D" | "E";

const VARIANTS: ReadonlyArray<PrototypeVariant<VariantKey>> = [
  { key: "A", name: "Treemap", stance: "Round one, Paimon only — kept as the record of what was compared" },
  { key: "B", name: "Heat matrix · selected", stance: "The quick look (owner, 2026-09-02): two axes × cells for eight formats, metadata bars above, ranges open on click" },
  { key: "C", name: "Icicle", stance: "Rounds two and three — replaced by B as the quick look; kept as the record, and as E's picture" },
  { key: "D", name: "Heat ledger", stance: "Round one, Paimon only — kept as the record of what was compared" },
  { key: "E", name: "Linked layers", stance: "Every layer page draws its subject's matrix — Parquet column chunk × page, the rest children × role — held to a row cap that loads once per layer; click to move, hover to light the Outline and the ledger" },
];

const MOCK_WARNING =
  "Browser preview shows an illustrative target. Loads are generated, deterministic, and only as shaped as a real warehouse table or export file; nothing here was read from a source.";

const ORDERS_FIELDS: PaimonField[] = [
  { id: 0, name: "dt", dataType: "STRING NOT NULL", nullable: false, primaryKey: true, partitionKey: true },
  { id: 1, name: "order_id", dataType: "BIGINT NOT NULL", nullable: false, primaryKey: true, partitionKey: false },
  { id: 2, name: "customer_id", dataType: "BIGINT", nullable: true, primaryKey: false, partitionKey: false },
  { id: 3, name: "status", dataType: "STRING", nullable: true, primaryKey: false, partitionKey: false },
  { id: 4, name: "amount", dataType: "DECIMAL(12, 2)", nullable: true, primaryKey: false, partitionKey: false },
  { id: 5, name: "currency", dataType: "STRING", nullable: true, primaryKey: false, partitionKey: false },
  { id: 6, name: "placed_at", dataType: "TIMESTAMP(3)", nullable: true, primaryKey: false, partitionKey: false },
  { id: 7, name: "updated_at", dataType: "TIMESTAMP(3)", nullable: true, primaryKey: false, partitionKey: false },
  { id: 8, name: "channel", dataType: "STRING", nullable: true, description: "Added by ALTER TABLE (schema-2)", primaryKey: false, partitionKey: false },
];

const FIXTURE_FIELDS: PaimonField[] = [
  { id: 0, name: "region", dataType: "STRING NOT NULL", nullable: false, primaryKey: true, partitionKey: true },
  { id: 1, name: "id", dataType: "INT NOT NULL", nullable: false, primaryKey: true, partitionKey: false },
  { id: 2, name: "name", dataType: "STRING", nullable: true, primaryKey: false, partitionKey: false },
];

const isDevelopment = import.meta.env.DEV;

function readVariant(): VariantKey {
  const value = new URLSearchParams(window.location.search).get("variant")?.toUpperCase();
  return value === "A" || value === "C" || value === "D" || value === "E" ? value : "B";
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

/** Round one's Paimon overview, for the frozen variants. */
function paimonOverviewFor(kase: QuickLookCase): PaimonTableOverview {
  const { table } = kase;
  const manifests = manifestsOf(table);
  const head = table.partitions[table.partitions.length - 1];
  const warehouse = kase.id === "orders";
  return {
    ...mockPaimonOverview,
    sessionId: `session_quick_look_${kase.id}`,
    sourceName: table.name,
    sourcePath: warehouse
      ? "/Users/you/Data/warehouse/sales.db/orders"
      : "/Users/you/Source/prisena/test-data/paimon/partitioned_buckets",
    sourceRevision: `${table.branch}@snapshot-${table.snapshotId}·schema-${table.schemaId}`,
    fileSize: table.data.bytes + table.metadata.bytes,
    modifiedAt: table.commitTime,
    warnings: [MOCK_WARNING],
    branch: table.branch,
    snapshotId: table.snapshotId,
    schemaId: table.schemaId,
    snapshotVersion: 3,
    commitKind: table.commitKind,
    totalRecordCount: table.data.records,
    deltaRecordCount: head?.records ?? 0,
    changelogRecordCount: 0,
    manifestCount: manifests.length,
    manifestEntryCount: manifests.reduce((sum, manifest) => sum + manifest.entries, 0),
    dataFileCount: table.data.fileCount,
    primaryKeys: table.primaryKeys,
    partitionKeys: [table.partitionKey],
    fields: warehouse ? ORDERS_FIELDS : FIXTURE_FIELDS,
    options: [
      { key: "bucket", value: String(table.bucketCount) },
      { key: "bucket-key", value: warehouse ? "order_id" : "id" },
      { key: "changelog-producer", value: "none" },
      { key: "deletion-vectors.enabled", value: warehouse ? "true" : "false" },
      { key: "file.format", value: "parquet" },
      { key: "merge-engine", value: "deduplicate" },
    ],
    snapshotJson: undefined,
    schemaJson: undefined,
  };
}

/**
 * The identity band's overview: each format's own shape, mock-backed, with the
 * readings the picture is drawn from written back into it so the band, the
 * status bar and the picture cannot disagree.
 */
function overviewForTarget(table: LakeTable): FileOverview {
  const { root } = table;
  const identity = {
    sessionId: `session_quick_look_${table.format}`,
    sourceName: table.name,
    sourcePath: table.sourcePath,
    sourceRevision: table.revision,
    fileSize: root.bytes + table.metadata.load.bytes,
    modifiedAt: table.committedAt,
    warnings: [MOCK_WARNING],
  };
  switch (table.format) {
    case "paimon":
      return {
        ...mockPaimonOverview,
        ...identity,
        sourceRevision: `main@snapshot-${table.snapshotId ?? 0}·schema-${table.schemaId ?? 0}`,
        branch: "main",
        snapshotId: table.snapshotId,
        schemaId: table.schemaId ?? 0,
        totalRecordCount: root.records,
        dataFileCount: root.fileCount,
        partitionKeys: ["dt"],
        snapshotJson: undefined,
        schemaJson: undefined,
      };
    case "iceberg": {
      const mock = mockIcebergOverview(identity.sessionId);
      return {
        ...mock,
        ...identity,
        boundSnapshot: { ...mock.boundSnapshot, snapshotId: table.revisionId, schemaId: 3 },
      };
    }
    case "delta": {
      const mock = mockDeltaOverview(identity.sessionId);
      return {
        ...mock,
        ...identity,
        boundVersion: { ...mock.boundVersion, version: table.revisionId },
      };
    }
    case "hudi": {
      const mock = mockHudiOverview();
      return {
        ...mock,
        ...identity,
        boundInstant: { ...mock.boundInstant, requestedTime: table.revisionId },
      };
    }
    case "parquet": {
      const groups = root.children;
      const columns = groups[0]?.children.length ?? 0;
      return {
        ...mockOverview,
        ...identity,
        rowCount: root.records,
        rowGroupCount: groups.length,
        leafColumnCount: columns,
        compressedBytes: root.bytes,
        uncompressedBytes: Math.round(root.bytes / 0.31),
        footerBytes: table.metadata.heads[0]?.node.bytes ?? 0,
        parquetVersion: "2.6",
        createdBy: "parquet-mr version 1.14.1",
      };
    }
    case "orc":
      return {
        ...mockOrcOverview,
        ...identity,
        rowCount: root.records,
        stripeCount: root.children.length,
        streamCount: root.fileCount,
        typeCount: root.children[0]?.children.length ?? 0,
      };
    case "avro":
      return {
        ...mockAvroOverview,
        ...identity,
        blockCount: root.children.length,
        objectCount: root.records,
        headerBytes: table.metadata.heads[0]?.node.bytes ?? 0,
      };
    case "csv":
      return { ...mockCsvOverview, ...identity, rowCount: root.records };
  }
}

function factRows(facts: ReadonlyArray<[string, string]>): EvidenceRow[] {
  return facts.map(([term, value], index) => ({
    term,
    value: { kind: "text", value },
    rank: index < 2 ? "lead" : index === facts.length - 1 ? "trace" : "support",
  }));
}

export function PaimonQuickLookPrototype() {
  const { t, formats } = useI18n();
  const [variant, setVariant] = useState<VariantKey>(readVariant);
  const [caseId, setCaseId] = useState<string>(QUICK_LOOK_CASES[0].id);
  const [family, setFamily] = useState<TargetFamily>("table");
  const [kind, setKind] = useState<TargetKind>("paimon");
  const [size, setSize] = useState<LakeSize>("production");
  const [metric, setMetric] = useState<LoadMetric>("bytes");
  const [scale, setScale] = useState<LoadScale>("linear");
  const [palette, setPalette] = useState<PaletteKey>("heat");
  const [scope, setScope] = useState<LakeScope>("focus");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  // Variant E: the one address the picture, the pages, the breadcrumb and the
  // Outline share, and the one hover id that lights a node in all of them.
  const [route, setRoute] = useState<RoutePath>(readRoute);
  const [hoverId, setHoverId] = useState<string | null>(null);
  // Which layers have been asked to draw every row. This is the Tab's state:
  // it survives every move within the tab and dies with it, which is why it
  // is keyed by target and layer rather than kept inside the picture.
  const [loadedLayers, setLoadedLayers] = useState<ReadonlySet<string>>(() => new Set());
  const [dockState, setDockState] = useState<WorkbenchLayoutState>(() => {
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

  // B and C share the format/family/size chrome; only the picture differs.
  const roundTwo = variant === "C" || variant === "B";
  const linked = variant === "E";
  const activeCase = QUICK_LOOK_CASES.find((kase) => kase.id === caseId) ?? QUICK_LOOK_CASES[0];
  const target = useMemo(() => quickLookTarget(kind, size), [kind, size]);
  const overview = useMemo(
    () => (roundTwo || linked ? overviewForTarget(target) : paimonOverviewFor(activeCase)),
    [roundTwo, linked, target, activeCase],
  );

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
    setSelectedId(null);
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
      const element = event.target as HTMLElement | null;
      if (
        element?.closest(
          "input, textarea, select, button, [contenteditable='true'], [role='tab'], [role='treeitem'], [role='separator'], [role='gridcell']",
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

  const openCase = useCallback((id: string) => {
    setCaseId(id);
    setSelectedId(null);
  }, []);
  const openTarget = useCallback((next: TargetKind) => {
    setKind(next);
    setFamily(targetEntry(next).family);
    setSelectedId(null);
    // A route belongs to one target; a new target opens at its root.
    setRoute([]);
    writeRoute([]);
  }, []);
  const chooseFamily = useCallback((next: TargetFamily) => {
    setFamily(next);
    setKind(targetsInFamily(next)[0].key);
    setSelectedId(null);
    setRoute([]);
    writeRoute([]);
  }, []);
  const chooseSize = useCallback((next: LakeSize) => {
    setSize(next);
    setSelectedId(null);
    setRoute([]);
    writeRoute([]);
  }, []);
  const navigate = useCallback((path: RoutePath) => {
    setRoute(path);
    writeRoute(path);
    setSelectedId(null);
    setHoverId(null);
    // Opening a page starts at its top, as the production route change does.
    rootRef.current?.querySelector(".session-page-scroll")?.scrollTo({ top: 0 });
  }, []);

  const layerKey = (path: RoutePath) => `${target.format}:${size}:${path.join("/")}`;
  const loaded = (path: RoutePath) => loadedLayers.has(layerKey(path));
  const loadLayer = useCallback((key: string) => {
    setLoadedLayers((current) => {
      if (current.has(key)) return current;
      const next = new Set(current);
      next.add(key);
      return next;
    });
  }, []);

  const controls: LakeControls = useMemo(
    () => ({
      metric,
      scale,
      selectedId,
      palette,
      scope,
      onMetric: setMetric,
      onScale: setScale,
      onSelect: setSelectedId,
      onPalette: setPalette,
      onScope: setScope,
    }),
    [metric, scale, selectedId, palette, scope],
  );
  const paimonControls: QuickLookControls = controls;

  const currentVariant = VARIANTS.find((item) => item.key === variant) ?? VARIANTS[0];
  const entry = targetEntry(kind);
  const routeList = useMemo(() => routeNodes(target, route), [target, route]);
  const subjectNode = routeList[routeList.length - 1];
  const layer = useMemo(
    () => (linked ? layerPage(target, routeList, formats) : null),
    [linked, target, routeList, formats],
  );
  const layerCrossable = useMemo(
    () => (linked ? matrixSourceFor(target, subjectNode, routeList.length - 1) !== null : true),
    [linked, target, subjectNode, routeList],
  );
  const page = roundTwo
    ? targetPage(target, controls, formats, variant, {
        expanded: loaded([]),
        onExpand: () => loadLayer(layerKey([])),
      })
    : paimonPage(activeCase, overview as PaimonTableOverview, variant, paimonControls, formats, t);

  return (
    <div ref={rootRef} className="prototype-root pql-prototype-root">
      <div className="inspector-workbench pql-workbench" data-variant={variant}>
        <AppChrome
          center={(
            <div className="pql-command-center" role="status">
              <WorkbenchIcon name={roundTwo ? entry.icon : "paimon"} />
              <strong>{roundTwo || linked ? "Quick look" : "Paimon quick look"}</strong>
              <span>{currentVariant.key} · {currentVariant.name}</span>
            </div>
          )}
          actions={(
            <>
              <WorkbenchLayoutControls projection={projection} onTransition={transitionDock} />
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
              onToggle={() =>
                transitionDock(
                  projection.regions.primarySidebar.visible
                    ? { type: "region.toggle", region: "primarySidebar" }
                    : { type: "view.reveal", view: "workspaceExplorer" },
                )}
            />
          )}
          editor={(
            <PrototypeEditor
              tabs={roundTwo || linked
                ? targetsInFamily(family).map((item) => ({
                    id: item.key,
                    label: quickLookTarget(item.key, size).name,
                    icon: item.icon,
                    active: item.key === kind,
                    onActivate: () => openTarget(item.key),
                  }))
                : QUICK_LOOK_CASES.map((kase) => ({
                    id: kase.id,
                    label: kase.tabLabel,
                    icon: "paimon" as const,
                    active: kase.id === activeCase.id,
                    onActivate: () => openCase(kase.id),
                  }))}
              crumbs={linked
                ? routeList.map((node, index) => ({
                    label: index === 0 ? target.name : crumbLabel(node),
                    icon: index === 0 ? entry.icon : subjectIcon(node.kind),
                    toneClass: index === 0 ? "is-tone-file" : crumbToneClass(node.kind),
                    onActivate: index === routeList.length - 1 ? undefined : () => navigate(route.slice(0, index)),
                  }))
                : [{
                    label: roundTwo ? target.name : activeCase.table.name,
                    icon: roundTwo ? entry.icon : "paimon",
                    toneClass: "is-tone-file",
                  }]}
            >
              <div className="pql-mock-banner" role="note">
                <strong>PROTOTYPE · BROWSER MOCK</strong>
                {linked ? (
                  <>
                    <span>
                      {entry.label} · {target.layers.join(" › ")} · the picture is the address ·{" "}
                      {routeList.length === 1 ? "overview" : routeList.slice(1).map(crumbLabel).join(" › ")}
                    </span>
                    <Segmented
                      label="Family"
                      value={family}
                      options={FAMILIES.map((item) => item.key)}
                      render={(key) => FAMILIES.find((item) => item.key === key)?.label ?? key}
                      onChange={chooseFamily}
                    />
                    <Segmented
                      label="Size"
                      value={size}
                      options={LAKE_SIZES.map((item) => item.key)}
                      render={(key) => LAKE_SIZES.find((item) => item.key === key)?.label ?? key}
                      onChange={chooseSize}
                    />
                  </>
                ) : roundTwo ? (
                  <>
                    <span>
                      {entry.label} · {target.layers.join(" › ")} ·{" "}
                      {formats.number(countDescendants(target.root))} nodes
                    </span>
                    <Segmented
                      label="Family"
                      value={family}
                      options={FAMILIES.map((item) => item.key)}
                      render={(key) => FAMILIES.find((item) => item.key === key)?.label ?? key}
                      onChange={chooseFamily}
                    />
                    <Segmented
                      label="Size"
                      value={size}
                      options={LAKE_SIZES.map((item) => item.key)}
                      render={(key) => LAKE_SIZES.find((item) => item.key === key)?.label ?? key}
                      onChange={chooseSize}
                    />
                    <span className="pql-mock-banner__note">
                      {LAKE_SIZES.find((item) => item.key === size)?.note}
                    </span>
                  </>
                ) : (
                  <span>
                    Round one · Paimon Overview with the Quick look rendered by variant{" "}
                    {currentVariant.key} — {currentVariant.stance}
                  </span>
                )}
              </div>
              <div className="session-page-scroll">
                <div className="session-page-content">
                  {linked && layer ? (
                    <AccountGridPage
                      identity={layer.subject ? (
                        <AccountSubjectBar
                          icon={layer.subject.icon}
                          tone={layer.subject.tone}
                          kind={layer.subject.kind}
                          name={layer.subject.name}
                          address={layer.subject.address}
                        />
                      ) : (
                        <TargetHeader overview={overview} />
                      )}
                      claims={layer.claims}
                      boundary={(
                        <AccountBoundary scope={layer.boundaryScope} warnings={[MOCK_WARNING]} />
                      )}
                    >
                      <AccountCard
                        id="quick-look"
                        icon="evidence"
                        tone="data"
                        title={layer.quickLookTitle}
                        bodyKind="facts"
                        question={layerCrossable
                          ? "What does this layer hold, and which of its members is heavy?"
                          : `A ${subjectNode.kind.toLowerCase()} is the deepest addressable unit; its readings are in its own account below.`}
                        coverage={layerCrossable
                          ? layer.quickLookCoverage
                          : { kind: "notApplicable", reason: `a ${subjectNode.kind.toLowerCase()} has no members to cross` }}
                        provenance="accountDerived"
                        wide
                        className="pql-card"
                      >
                        {layerCrossable ? (
                          <LakeMatrix
                            table={target}
                            controls={controls}
                            formats={formats}
                            subject={subjectNode}
                            depth={routeList.length - 1}
                            expanded={loaded(route)}
                            onExpand={() => loadLayer(layerKey(route))}
                            link={{ hoverId, onHover: setHoverId, onNavigate: navigate }}
                          />
                        ) : undefined}
                      </AccountCard>
                      <AccountCard
                        id="layer-facts"
                        icon={layer.subject?.icon ?? "snapshot"}
                        tone={layer.subject?.tone ?? "snapshot"}
                        title={layer.factsTitle}
                        bodyKind="facts"
                        coverage={{ kind: "complete", retained: layer.factsRows.length }}
                        provenance="sourceArtifact"
                      >
                        <AccountFacts rows={layer.factsRows} label={layer.factsTitle} />
                      </AccountCard>
                      {layer.shapeTitle && (
                        <AccountCard
                          id="layer-shape"
                          icon="schema"
                          tone="schema"
                          title={layer.shapeTitle}
                          bodyKind="facts"
                          coverage={{ kind: "complete", retained: layer.shapeRows.length }}
                          provenance="sourceArtifact"
                        >
                          <AccountFacts rows={layer.shapeRows} label={layer.shapeTitle} />
                        </AccountCard>
                      )}
                      {layer.childrenTitle && (
                        <AccountCard
                          id="layer-children"
                          icon={subjectIcon(subjectNode.children[0]?.kind ?? "")}
                          tone="data"
                          title={layer.childrenTitle}
                          bodyKind="collection"
                          question="Each row is one node the picture's next row draws. Hover lights both; click opens its page."
                          coverage={{ kind: "complete", retained: subjectNode.children.length }}
                          provenance="sourceArtifact"
                        >
                          <ChildrenLedger
                            table={target}
                            parent={subjectNode}
                            controls={controls}
                            formats={formats}
                            hoverId={hoverId}
                            onHover={setHoverId}
                            onNavigate={navigate}
                          />
                        </AccountCard>
                      )}
                    </AccountGridPage>
                  ) : (
                  <AccountGridPage
                    identity={<TargetHeader overview={overview} />}
                    claims={page.claims}
                    boundary={(
                      <AccountBoundary scope={page.boundaryScope} warnings={[MOCK_WARNING]} />
                    )}
                  >
                    <AccountCard
                      id="quick-look"
                      icon="evidence"
                      tone="data"
                      title="Quick look"
                      bodyKind="facts"
                      question={page.question}
                      coverage={page.coverage}
                      provenance="accountDerived"
                      wide
                      className="pql-card"
                    >
                      {page.body}
                    </AccountCard>
                    <AccountCard
                      id="bound-revision"
                      icon="snapshot"
                      tone="snapshot"
                      title={page.revisionTitle}
                      bodyKind="facts"
                      coverage={{ kind: "complete", retained: page.revisionRows.length }}
                      provenance={page.revisionProvenance}
                    >
                      <AccountFacts rows={page.revisionRows} label={page.revisionTitle} />
                    </AccountCard>
                    <AccountCard
                      id="table-shape"
                      icon="schema"
                      tone="schema"
                      title={page.shapeTitle}
                      bodyKind="facts"
                      coverage={{ kind: "complete", retained: page.shapeRows.length }}
                      provenance="sourceArtifact"
                    >
                      <AccountFacts rows={page.shapeRows} label={page.shapeTitle} />
                    </AccountCard>
                  </AccountGridPage>
                  )}
                </div>
              </div>
            </PrototypeEditor>
          )}
          renderView={(view) => {
            if (view === "workspaceExplorer") {
              return roundTwo || linked
                ? <TargetExplorer kind={kind} size={size} onOpen={openTarget} />
                : <PaimonExplorer activeCaseId={activeCase.id} onOpen={openCase} />;
            }
            if (view === "activeTabOutline") {
              return linked ? (
                <LinkedOutline
                  table={target}
                  route={route}
                  hoverId={hoverId}
                  onHover={setHoverId}
                  onNavigate={navigate}
                />
              ) : (
                <PrototypeOutline
                  kind={roundTwo ? kind : "paimon"}
                  name={roundTwo ? target.name : activeCase.table.name}
                />
              );
            }
            return (
              <div className="pql-tool-empty">
                <strong>Not part of this prototype</strong>
                <span>Only Explorer and Outline are mocked beside the middle page.</span>
              </div>
            );
          }}
        />

        <StatusBar overview={overview} queryRunning={false} browserPreview />
      </div>

      {isDevelopment && (
        <PrototypeSwitcher
          current={currentVariant}
          onPrevious={() => cycleVariant(-1)}
          onNext={() => cycleVariant(1)}
          className="pql-switcher prototype-switcher"
        />
      )}
    </div>
  );
}

interface PageParts {
  claims: AccountClaim[];
  /** Absent when the format declares no structure to draw. */
  body?: ReactNode;
  coverage: AccountCoverage;
  question?: string;
  revisionTitle: string;
  revisionRows: EvidenceRow[];
  revisionProvenance: "sourceArtifact" | "applicationContract";
  shapeTitle: string;
  shapeRows: EvidenceRow[];
  boundaryScope: string;
}

function targetPage(
  table: LakeTable,
  controls: LakeControls,
  formats: ReturnType<typeof useI18n>["formats"],
  variant: VariantKey,
  cap: { expanded: boolean; onExpand(): void },
): PageParts {
  const matrix = variant === "B";
  const { root } = table;
  const isTable = table.family === "table";
  const leafWord = `${table.leafKind}s`;
  const claims: AccountClaim[] = [
    {
      id: "records",
      icon: "results",
      tone: "data",
      label: table.recordWord,
      value: formats.compact(root.records),
      of: isTable
        ? `${formats.number(root.records)} physical records, never logical rows`
        : `${formats.number(root.records)} declared by this file`,
    },
    {
      id: "revision",
      icon: "snapshot",
      tone: "snapshot",
      label: table.revisionKind,
      value: table.revisionValue,
      of: table.revision,
    },
    {
      id: "leaves",
      icon: "dataFile",
      tone: "data-file",
      label: leafWord,
      value: formats.compact(root.fileCount),
      of: `${formats.bytes(root.bytes)} in ${formats.number(root.fileCount)} ${leafWord.toLowerCase()}`,
    },
    {
      id: "metadata",
      icon: "manifest",
      tone: "manifest",
      label: "Metadata artifacts",
      value: table.metadata.load.fileCount === 0
        ? "none"
        : formats.compact(table.metadata.load.fileCount),
      of: table.metadata.load.fileCount === 0
        // Not a failure: CSV has no metadata of its own, and the contract that
        // reads it is Prisena's rather than the source's.
        ? "the format declares none; the Read Contract is the application's"
        : `${formats.bytes(table.metadata.load.bytes)} across ${formats.number(table.metadata.load.fileCount)} artifacts`,
    },
  ];
  return {
    claims,
    body: table.absence
      ? undefined
      : matrix
        ? (
          <LakeMatrix
            table={table}
            controls={controls}
            formats={formats}
            expanded={cap.expanded}
            onExpand={cap.onExpand}
          />
        )
        : <LakeIcicle table={table} controls={controls} formats={formats} />,
    coverage: table.absence
      ? { kind: "notApplicable", reason: table.absence.reason }
      : { kind: "complete", retained: root.fileCount },
    question: table.absence
      ? table.absence.detail
      : matrix
        ? "Which rows are heavy, and which columns are hot?"
        : "Where is the data, and how loaded is each part?",
    revisionTitle: table.identityTitle,
    revisionRows: factRows(table.facts),
    revisionProvenance: table.format === "csv" ? "applicationContract" : "sourceArtifact",
    shapeTitle: isTable ? "Table shape" : "File shape",
    shapeRows: factRows(table.shape),
    boundaryScope: `${table.name} · ${table.revision}`,
  };
}

function paimonPage(
  kase: QuickLookCase,
  overview: PaimonTableOverview,
  variant: VariantKey,
  controls: QuickLookControls,
  formats: ReturnType<typeof useI18n>["formats"],
  t: ReturnType<typeof useI18n>["t"],
): PageParts {
  const { table } = kase;
  const manifests = manifestsOf(table);
  const body = variant === "A"
    ? <VariantTreemap table={table} controls={controls} formats={formats} />
    : <VariantLedger table={table} controls={controls} formats={formats} />;
  return {
    claims: paimonTableClaims({
      overview,
      activeFiles: table.data.fileCount,
      manifests: manifests.length,
      formats,
      t,
    }),
    body,
    coverage: { kind: "complete", retained: table.data.fileCount },
    question: "Where is the data, and how loaded is each part?",
    revisionTitle: "Bound revision",
    revisionProvenance: "sourceArtifact",
    revisionRows: [
      { term: "Branch", value: { kind: "text", value: table.branch }, rank: "lead" },
      { term: "Snapshot", value: { kind: "text", value: `#${table.snapshotId} · ${table.commitKind}` }, rank: "lead" },
      { term: "Schema", value: { kind: "text", value: `schema-${table.schemaId}` } },
      { term: "Committed", value: { kind: "text", value: formats.sourceDateTime(table.commitTime) } },
      { term: "Manifest lists", value: { kind: "count", value: table.manifestLists.length } },
      { term: "Manifests", value: { kind: "count", value: manifests.length } },
      { term: "Manifest entries", value: { kind: "count", value: manifests.reduce((sum, manifest) => sum + manifest.entries, 0) } },
      {
        term: "Index manifest",
        value: { kind: "text", value: table.indexManifest ? `${table.indexManifest.indexFiles.length} deletion-vector index files` : "none" },
        rank: "trace",
      },
    ],
    shapeTitle: "Table shape",
    shapeRows: [
      { term: "Partition key", value: { kind: "chips", values: [table.partitionKey] }, rank: "lead" },
      { term: "Buckets", value: { kind: "text", value: `fixed · ${table.bucketCount}` }, rank: "lead" },
      { term: "Primary keys", value: { kind: "chips", values: table.primaryKeys } },
      { term: "Fields", value: { kind: "count", value: table.fieldCount } },
      { term: "file.format", value: { kind: "code", value: "parquet" } },
      { term: "merge-engine", value: { kind: "code", value: "deduplicate" } },
      { term: "deletion-vectors.enabled", value: { kind: "code", value: table.indexManifest ? "true" : "false" }, rank: "trace" },
    ],
    boundaryScope: `${table.name} · ${table.branch} @ snapshot-${table.snapshotId}`,
  };
}

interface PrototypeTab {
  id: string;
  label: string;
  icon: WorkbenchIconName;
  active: boolean;
  onActivate(): void;
}

interface PrototypeCrumb {
  label: string;
  icon: WorkbenchIconName;
  toneClass: string;
  onActivate?(): void;
}

function PrototypeEditor({
  tabs,
  crumbs,
  strip,
  children,
}: {
  tabs: PrototypeTab[];
  crumbs: PrototypeCrumb[];
  /** Variant E's strip placement: the picture as navigation chrome. */
  strip?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="pql-editor">
      <div className="pql-editor__nav">
      <div className="pane-managed-navigation">
        <div className="pane-tab-bar">
          <div className="pane-local-tabs" role="tablist" aria-label="Prototype targets">
            {tabs.map((tab) => (
              <div
                key={tab.id}
                className={`workbench-tab ${tab.active ? "is-active" : ""}`}
                role="presentation"
              >
                <button type="button" role="tab" aria-selected={tab.active} onClick={tab.onActivate}>
                  <span className={`workbench-tab__icon workbench-icon--${tab.icon}`}>
                    <WorkbenchIcon name={tab.icon} />
                  </span>
                  <span className="workbench-tab__name">{tab.label}</span>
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
                {crumbs.map((crumb, index) => (
                  <li key={`${index}:${crumb.label}`}>
                    <button
                      type="button"
                      className={`structural-breadcrumbs__item ${crumb.toneClass}${index === crumbs.length - 1 ? " is-current" : ""}`}
                      onClick={crumb.onActivate}
                      aria-current={index === crumbs.length - 1 ? "page" : undefined}
                    >
                      <span className="structural-breadcrumbs__item-icon">
                        <WorkbenchIcon name={crumb.icon} />
                      </span>
                      <span className="structural-breadcrumbs__item-label">{crumb.label}</span>
                    </button>
                    {index < crumbs.length - 1 ? (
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
      {strip}
      </div>
      <div className="pql-editor__content">{children}</div>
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
    <nav className="activity-bar pql-activity" aria-label="Prototype activity bar">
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

function PaimonExplorer({
  activeCaseId,
  onOpen,
}: {
  activeCaseId: string;
  onOpen(caseId: string): void;
}) {
  return (
    <div className="pql-explorer">
      <p className="pql-explorer__root">
        <WorkbenchIcon name="root" /> Browser Mock / warehouse
      </p>
      <ul>
        {QUICK_LOOK_CASES.map((kase) => (
          <li key={kase.id}>
            <button
              type="button"
              className={kase.id === activeCaseId ? "is-active" : undefined}
              onClick={() => onOpen(kase.id)}
            >
              <span className="workbench-icon--paimon">
                <WorkbenchIcon name="paimon" />
              </span>
              <span className="pql-explorer__name">{kase.tabLabel}</span>
              <span className="pql-explorer__status">{kase.statusLine}</span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

function TargetExplorer({
  kind,
  size,
  onOpen,
}: {
  kind: TargetKind;
  size: LakeSize;
  onOpen(kind: TargetKind): void;
}) {
  return (
    <div className="pql-explorer">
      {FAMILIES.map((group) => (
        <div key={group.key}>
          <p className="pql-explorer__root">
            <WorkbenchIcon name={group.key === "table" ? "root" : "folder"} /> {group.label}
          </p>
          <ul>
            {TARGETS.filter((item) => item.family === group.key).map((item) => {
              const table = quickLookTarget(item.key, size);
              return (
                <li key={item.key}>
                  <button
                    type="button"
                    className={item.key === kind ? "is-active" : undefined}
                    onClick={() => onOpen(item.key)}
                  >
                    <span className={`workbench-icon--${item.icon}`}>
                      <WorkbenchIcon name={item.icon} />
                    </span>
                    <span className="pql-explorer__name">{table.name}</span>
                    <span className="pql-explorer__status">{item.label}</span>
                  </button>
                </li>
              );
            })}
          </ul>
        </div>
      ))}
    </div>
  );
}

const OUTLINES: Record<TargetKind, ReadonlyArray<{ id: string; label: string; depth: number; icon: WorkbenchIconName }>> = {
  paimon: [
    { id: "current-revision", label: "Bound revision", depth: 1, icon: "snapshot" },
    { id: "metadata-lineage", label: "Metadata lineage", depth: 2, icon: "outline" },
    { id: "snapshot", label: "Snapshot metadata", depth: 3, icon: "snapshot" },
    { id: "schema", label: "Bound schema", depth: 3, icon: "schema" },
    { id: "manifests", label: "Manifest occurrences", depth: 3, icon: "manifest" },
    { id: "current-state", label: "Current state", depth: 2, icon: "dataFile" },
    { id: "data-files", label: "Data file membership", depth: 3, icon: "dataFile" },
    { id: "layout", label: "Physical layout", depth: 3, icon: "range" },
    { id: "changelog", label: "Changelog artifacts", depth: 3, icon: "manifest" },
    { id: "indexes", label: "Table indexes", depth: 3, icon: "range" },
    { id: "query", label: "Query", depth: 1, icon: "query" },
  ],
  iceberg: [
    { id: "bound-snapshot", label: "Bound snapshot", depth: 1, icon: "snapshot" },
    { id: "summary", label: "Snapshot summary", depth: 2, icon: "snapshot" },
    { id: "schema", label: "Schema", depth: 2, icon: "schema" },
    { id: "specs", label: "Partition specs", depth: 2, icon: "range" },
    { id: "manifests", label: "Manifest occurrences", depth: 2, icon: "manifest" },
    { id: "entries", label: "Manifest entries", depth: 2, icon: "manifest" },
    { id: "identities", label: "File identities", depth: 2, icon: "dataFile" },
    { id: "query", label: "Query", depth: 1, icon: "query" },
  ],
  delta: [
    { id: "bound-version", label: "Bound version", depth: 1, icon: "snapshot" },
    { id: "protocol", label: "Protocol", depth: 2, icon: "schema" },
    { id: "metadata", label: "Metadata", depth: 2, icon: "schema" },
    { id: "log", label: "Log artifacts", depth: 2, icon: "manifest" },
    { id: "actions", label: "Action occurrences", depth: 2, icon: "manifest" },
    { id: "active", label: "Active files", depth: 2, icon: "dataFile" },
    { id: "tombstones", label: "Tombstones", depth: 2, icon: "dataFile" },
    { id: "query", label: "Query", depth: 1, icon: "query" },
  ],
  hudi: [
    { id: "bound-instant", label: "Bound instant", depth: 1, icon: "snapshot" },
    { id: "timeline", label: "Timeline", depth: 2, icon: "manifest" },
    { id: "partitions", label: "Partitions", depth: 2, icon: "range" },
    { id: "groups", label: "File groups", depth: 2, icon: "dataFile" },
    { id: "slices", label: "File slices", depth: 2, icon: "dataFile" },
    { id: "artifacts", label: "Artifacts", depth: 2, icon: "dataFile" },
    { id: "query", label: "Query", depth: 1, icon: "query" },
  ],
  parquet: [
    { id: "schema", label: "Schema", depth: 1, icon: "schema" },
    { id: "row-groups", label: "Row groups", depth: 1, icon: "rowGroup" },
    { id: "row-group", label: "Row group 0", depth: 2, icon: "rowGroup" },
    { id: "chunks", label: "Column chunks", depth: 3, icon: "columnChunk" },
    { id: "pages", label: "Pages", depth: 4, icon: "page" },
    { id: "storage", label: "Stored bytes", depth: 1, icon: "evidence" },
    { id: "preview", label: "Preview", depth: 1, icon: "preview" },
    { id: "query", label: "Query", depth: 1, icon: "query" },
  ],
  orc: [
    { id: "schema", label: "Schema", depth: 1, icon: "schema" },
    { id: "stripes", label: "Stripes", depth: 1, icon: "rowGroup" },
    { id: "stripe", label: "Stripe 0", depth: 2, icon: "rowGroup" },
    { id: "columns", label: "Columns", depth: 3, icon: "columnChunk" },
    { id: "streams", label: "Streams", depth: 4, icon: "page" },
    { id: "preview", label: "Preview", depth: 1, icon: "preview" },
    { id: "query", label: "Query", depth: 1, icon: "query" },
  ],
  avro: [
    { id: "header", label: "Header", depth: 1, icon: "manifest" },
    { id: "schema", label: "Writer schema", depth: 1, icon: "schema" },
    { id: "blocks", label: "Data blocks", depth: 1, icon: "page" },
    { id: "block", label: "Block 0", depth: 2, icon: "page" },
    { id: "preview", label: "Preview", depth: 1, icon: "preview" },
    { id: "query", label: "Query", depth: 1, icon: "query" },
  ],
  csv: [
    { id: "contract", label: "Read contract", depth: 1, icon: "schema" },
    { id: "fields", label: "Fields", depth: 1, icon: "columns" },
    { id: "preview", label: "Preview", depth: 1, icon: "preview" },
    { id: "query", label: "Query", depth: 1, icon: "query" },
  ],
};

function PrototypeOutline({ kind, name }: { kind: TargetKind; name: string }) {
  const entry = targetEntry(kind);
  return (
    <div className="pql-outline">
      <button
        type="button"
        className="pql-outline__item is-active"
        style={{ paddingInlineStart: "8px" }}
        title="Static mock of the production Outline"
      >
        <WorkbenchIcon name={entry.icon} />
        <span>{name}</span>
      </button>
      {OUTLINES[kind].map((node) => (
        <button
          key={node.id}
          type="button"
          className="pql-outline__item"
          style={{ paddingInlineStart: `${8 + node.depth * 12}px` }}
          title="Static mock of the production Outline"
        >
          <WorkbenchIcon name={node.icon} />
          <span>{node.label}</span>
        </button>
      ))}
      <p className="pql-outline__note">
        The Outline stays the production address projection; the quick look is a
        picture on the Overview, not a second wayfinding owner (ADR-0074).
      </p>
    </div>
  );
}
