import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";
import {
  inspectorApi,
  type ConnectionRegistryRuntime,
} from "../../api";
import { useI18n, type MessageKey } from "../../i18n";
import { cx } from "../../shared/classNames";
import { Popover } from "../overlays/Popover";
import type {
  InspectionRoute,
  InspectionTabBinding,
  WorkspaceRootBinding,
  WorkspaceSplitNode,
} from "../../types";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";
import {
  useWorkbenchActions,
  useWorkbenchLayout,
} from "./WorkbenchProjectionContext";
import { inspectionNavigationLabels } from "./inspectionNavigationLabels";
import {
  projectQuickInspectionNavigation,
} from "./inspectionNavigationModel";
import { matchRange } from "./quickInputMatch";
import { workbenchTabTitle } from "./workbenchTabPresentation";
import type { WorkbenchWindowCapabilities } from "./workbenchWindowRole";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { BUILD_FORMAT_DELTA, BUILD_FORMAT_HUDI, BUILD_FORMAT_ICEBERG, isBuiltInspectionFormat } from "../../buildSelection";
import { openingTargetLabel } from "../../workbench/openAttemptPresentation";
import { generationPhaseLabelKey } from "../generator/generationPresentation";
import { hudiRoute, paimonRoute } from "../../workbench/inspectionRoute";
import { icebergRouteTitle } from "../iceberg/IcebergStructureViews";
import { deltaRouteTitle } from "../delta/DeltaStructureViews";
import { hudiRouteTitle } from "../hudi/HudiStructureViews";
import { useFormatCapabilities } from "../../formats/frontend";

type CommandGroup = "connections" | "tabs" | "routes" | "actions";
type QuickAccessMode = "all" | "connections";

interface CommandItem {
  id: string;
  group: CommandGroup;
  label: string;
  description: string;
  keywords: string;
  icon: WorkbenchIconName;
  run(): void;
}

export function isCommandCenterShortcut(event: Pick<
  globalThis.KeyboardEvent,
  "altKey" | "key" | "metaKey" | "shiftKey"
>): boolean {
  return event.metaKey
    && !event.shiftKey
    && !event.altKey
    && event.key.toLowerCase() === "p";
}

export function nextCommandCenterIndex(
  key: string,
  current: number,
  count: number,
): number | null {
  if (count === 0) return null;
  if (key === "ArrowDown") return (current + 1) % count;
  if (key === "ArrowUp") return (current - 1 + count) % count;
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  return null;
}

export function CommandCenter({
  capabilities,
  workspaceRoot,
  layout,
  explorerVisible,
  connectionPickerRequest,
  onToggleExplorer,
}: {
  capabilities: WorkbenchWindowCapabilities;
  workspaceRoot: WorkspaceRootBinding | null;
  layout: WorkspaceSplitNode;
  explorerVisible: boolean;
  connectionPickerRequest: number;
  onToggleExplorer(): void;
}) {
  const { t } = useI18n();
  const formatCapabilities = useFormatCapabilities();
  const {
    paneMap,
    paneIds,
    paneCount,
    activePaneId,
    rootSelectionInFlight,
  } = useWorkbenchLayout();
  const workspaceActions = useWorkbenchActions();
  const [open, setOpen] = useState(false);
  const [mode, setMode] = useState<QuickAccessMode>("all");
  const [query, setQuery] = useState("");
  const [highlighted, setHighlighted] = useState(0);
  const [connectionRuntime, setConnectionRuntime] = useState<
    ConnectionRegistryRuntime | null
  >(null);
  const [connectionsLoading, setConnectionsLoading] = useState(false);
  const connectionRequestSeen = useRef(0);
  const connectionLoadSequence = useRef(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const listboxId = `${useId()}-command-results`;
  const activePane = paneMap.get(activePaneId) ?? null;
  const activeSession = activePane?.activeSession ?? null;
  const activeTab = activeSession?.tab ?? null;
  const openingTab = activePane?.tabs.find((tab) => tab.tabId === activePane.activeTabId && tab.kind === "opening");
  useEffect(() => {
    if (
      connectionPickerRequest === 0
      || connectionPickerRequest === connectionRequestSeen.current
    ) return;
    connectionRequestSeen.current = connectionPickerRequest;
    connectionLoadSequence.current += 1;
    const sequence = connectionLoadSequence.current;
    setMode("connections");
    setQuery("");
    setConnectionsLoading(true);
    setConnectionRuntime(null);
    setOpen(true);
    void inspectorApi.getConnectionRegistry().then((runtime) => {
      if (connectionLoadSequence.current !== sequence) return;
      setConnectionRuntime(runtime);
      setConnectionsLoading(false);
    }).catch(() => {
      if (connectionLoadSequence.current !== sequence) return;
      setConnectionRuntime({ status: "unavailable" });
      setConnectionsLoading(false);
    });
  }, [connectionPickerRequest]);

  useEffect(() => () => {
    connectionLoadSequence.current += 1;
  }, []);

  const connectionItems = useMemo<CommandItem[]>(() => {
    if (rootSelectionInFlight || connectionRuntime?.status !== "ready") return [];
    const connections = [...connectionRuntime.registry.connections].sort((left, right) => (
      left.presentationOrder - right.presentationOrder
      || left.displayName.localeCompare(right.displayName)
    ));
    return connections.flatMap((connection) => (
      connectionRuntime.registry.mountedRoots
        .filter((root) => root.connectionId === connection.connectionId)
        .sort((left, right) => left.displayName.localeCompare(right.displayName))
        .map((root) => {
          const path = `s3://${root.bucket}${root.prefix ? `/${root.prefix}` : ""}`;
          return {
            id: `connection:${connection.connectionId}:${root.mountId}`,
            group: "connections" as const,
            label: connection.displayName,
            description: t("commandCenter.connectionPathDescription", {
              mount: root.displayName,
              path,
            }),
            keywords: `${connection.displayName} ${root.displayName} ${root.bucket} ${root.prefix} ${path}`,
            icon: "connections" as const,
            run: () => {
              void workspaceActions.openMountedRoot(root.mountId, "focusOrOpen");
            },
          };
        })
    ));
  }, [connectionRuntime, rootSelectionInFlight, t, workspaceActions]);
  const items = useMemo<CommandItem[]>(() => {
    const next: CommandItem[] = [];

    for (const [paneId, pane] of paneMap) {
      const column = paneIds.indexOf(paneId) + 1;
      for (const tab of pane.tabs) {
        const label = workbenchTabTitle(tab, t);
        if (tab.kind === "opening") {
          next.push({
            id: `tab:${tab.tabId}`, group: "tabs", label,
            // The same `kind · column N` shape every other Tab row uses. A slow
            // Open is exactly the Tab a reader comes here to find, and it was
            // the only row that would not say which column it had gone to.
            description: t("commandCenter.tabDescription", {
              kind: t(openingTargetLabel(tab.target)),
              route: t(tab.failure !== null ? "workspace.openFailed" : "workspace.openingTab"),
              column,
            }),
            keywords: [label, tab.target.sourcePath].filter(Boolean).join(" "),
            icon: tab.target.targetKind ? targetKindIcon[tab.target.targetKind] : "dataFile",
            run: () => workspaceActions.activateTab(paneId, tab.tabId),
          });
          continue;
        }
        if (tab.kind === "generation") {
          const description = t("commandCenter.tabDescription", {
            kind: t("commandCenter.generationTab"),
            route: t(generationPhaseLabelKey(tab.snapshot.phase)),
            column,
          });
          next.push({
            id: `tab:${tab.tabId}`,
            group: "tabs",
            label,
            description,
            keywords: `${label} ${description} ${tab.snapshot.destinationDisplayPath}`,
            icon: "generator",
            run: () => workspaceActions.activateTab(paneId, tab.tabId),
          });
          continue;
        }
        const description = t("commandCenter.tabDescription", {
          kind: tab.kind === "file"
            ? t("commandCenter.fileTab")
            : t("commandCenter.runTab"),
          route: commandRouteLabel(tab.route, t),
          column,
        });
        next.push({
          id: `tab:${tab.tabId}`,
          group: "tabs",
          label,
          description,
          keywords: `${label} ${description} ${tab.sourceName}`,
          icon: tab.kind === "run"
            ? "run"
            : tab.targetKind === "paimonTable"
              ? "paimon"
              : tab.targetKind === "icebergTable" ? "iceberg"
                : tab.targetKind === "deltaTable" ? "delta"
                  : tab.targetKind === "hudiTable" ? "hudi" : "parquet",
          run: () => workspaceActions.activateTab(paneId, tab.tabId),
        });
      }
    }

    if (activeSession && !activeSession.tab.closing) {
      const routes = projectQuickInspectionNavigation(
        activeSession,
        inspectionNavigationLabels(activeSession, t),
        formatCapabilities,
      );
      for (const item of routes) {
        next.push({
          id: `route:${item.id}`,
          group: "routes",
          label: item.label,
          description: item.path,
          keywords: `${item.label} ${item.path} ${activeSession.tab.sourceName}`,
          icon: "navigate",
          run: () => workspaceActions.navigate(activeSession.tab.tabId, item.route),
        });
      }
      if (
        activeSession.data.targetKind === "paimonTable"
        && activeSession.data.sessionProjection?.currentRevision
      ) {
        next.push({
          id: "action:paimon-reader-support",
          group: "actions",
          label: t("paimon.readerSupportTitle"),
          description: t("paimon.readerSupportDescription"),
          keywords: "paimon reader support format capabilities build",
          icon: "paimon",
          run: () => workspaceActions.navigate(activeSession.tab.tabId, {
            root: "file",
            file: paimonRoute({ page: "capabilities" }),
          }),
        });
      }
      // Hudi is the other format whose arena declares a per-family capability
      // matrix, so it earns the same entry. Iceberg and Delta state their gates
      // as one Query availability rather than a matrix, and their Overview
      // boundary already carries that.
      if (activeSession.data.targetKind === "hudiTable") {
        next.push({
          id: "action:hudi-capabilities",
          group: "actions",
          label: t("hudi.capabilitiesTitle"),
          description: t("hudi.capabilitiesSubtitle"),
          keywords: "hudi capabilities reader support format build disposition",
          icon: "hudi",
          run: () => workspaceActions.navigate(activeSession.tab.tabId, {
            root: "file",
            file: hudiRoute({ page: "capabilities" }),
          }),
        });
      }
    }

    if (!rootSelectionInFlight) {
      // The Root belongs to the window that owns this Workspace; an Editor
      // Window is offered the Opens, which land in whichever window is focused,
      // but never the command that would replace someone else's Root.
      if (capabilities.workspaceRootActions) next.push({
        id: "action:workspace-root",
        group: "actions",
        label: workspaceRoot
          ? t("commandCenter.replaceWorkspaceRoot")
          : t("commandCenter.openWorkspaceRoot"),
        description: t("commandCenter.workspaceRootDescription"),
        keywords: "open replace workspace root folder",
        icon: "root",
        run: () => { void workspaceActions.pickWorkspaceRoot(); },
      });
      const openActions: CommandItem[] = [{
        id: "action:open-parquet",
        group: "actions",
        label: t("commandCenter.openParquet"),
        description: t("commandCenter.nativePickerDescription"),
        keywords: "open parquet pq file native picker",
        icon: "parquet",
        run: () => { void workspaceActions.openFile(); },
      }, {
        id: "action:open-orc",
        group: "actions",
        label: t("commandCenter.openOrc"),
        description: t("commandCenter.nativePickerDescription"),
        keywords: "open orc file native picker stripe stream",
        icon: "orc",
        run: () => { void workspaceActions.openOrc(); },
      }, {
        id: "action:open-avro",
        group: "actions",
        label: t("commandCenter.openAvro"),
        description: t("commandCenter.nativePickerDescription"),
        keywords: "open avro ocf block schema native picker",
        icon: "avro",
        run: () => { void workspaceActions.openAvro(); },
      }, {
        id: "action:open-csv",
        group: "actions",
        label: t("commandCenter.openCsv"),
        description: t("commandCenter.nativePickerDescription"),
        keywords: "open csv utf8 header comma native picker",
        icon: "csv",
        run: () => { void workspaceActions.openCsv(); },
      }, {
        id: "action:open-paimon",
        group: "actions",
        label: t("commandCenter.openPaimon"),
        description: t("commandCenter.nativePickerDescription"),
        keywords: "open paimon table directory native picker",
        icon: "paimon",
        run: () => { void workspaceActions.openPaimonTable(); },
      }, {
        id: "action:open-iceberg",
        group: "actions",
        label: t("commandCenter.openIceberg"),
        description: t("commandCenter.nativePickerDescription"),
        keywords: "open iceberg explicit metadata json authorized root",
        icon: "iceberg",
        run: () => { void workspaceActions.openIcebergTable(); },
      }, {
        id: "action:open-delta",
        group: "actions",
        label: t("commandCenter.openDelta"),
        description: t("commandCenter.nativePickerDescription"),
        keywords: "open delta lake table directory exact log version",
        icon: "delta",
        run: () => { void workspaceActions.openDeltaTable(); },
      }, {
        id: "action:open-hudi",
        group: "actions",
        label: t("commandCenter.openHudi"),
        description: t("commandCenter.nativePickerDescription"),
        keywords: "open hudi table exact instant",
        icon: "hudi",
        run: () => { void workspaceActions.openHudiTable(); },
      }];
      next.push(...openActions.filter((action) => (
        isBuiltInspectionFormat(action.id.slice("action:open-".length))
      )));
    }

    if (capabilities.explorer) next.push({
      id: "action:toggle-explorer",
      group: "actions",
      label: explorerVisible
        ? t("commandCenter.hideExplorer")
        : t("commandCenter.showExplorer"),
      description: t("commandCenter.presentationOnly"),
      keywords: "toggle show hide explorer sidebar",
      icon: "explorer",
      run: onToggleExplorer,
    });

    // Layout only: these move Tabs between Panes and touch nothing native, so
    // ADR-0116 stopped gating them on an Open in flight — and a Root pick is
    // not even that. Gating them offered the command and then discarded it.
    if (
      activePane
      && activeTab
      && !activeTab.closing
      && activePane.tabs.length > 1
    ) {
      next.push({
        id: "action:split-right",
        group: "actions",
        label: t("commandCenter.splitRight"),
        description: t("commandCenter.layoutOnly"),
        keywords: "move split active tab right editor group pane",
        icon: "split",
        run: () => workspaceActions.splitTab(activeTab.tabId, activePaneId, "right"),
      }, {
        id: "action:split-down",
        group: "actions",
        label: t("commandCenter.splitDown"),
        description: t("commandCenter.layoutOnly"),
        keywords: "move split active tab down editor group pane",
        icon: "split",
        run: () => workspaceActions.splitTab(activeTab.tabId, activePaneId, "down"),
      });
    }

    if (activeTab && !activeTab.closing && paneCount > 1) {
      const otherPaneId = paneIds.find((paneId) => paneId !== activePaneId);
      if (otherPaneId) {
        next.push({
          id: "action:other-column",
          group: "actions",
          label: t("commandCenter.moveToOtherColumn"),
          description: t("commandCenter.layoutOnly"),
          keywords: "move active tab other column pane",
          icon: "move",
          run: () => workspaceActions.moveTab(activeTab.tabId, otherPaneId),
        });
      }
    }

    if (paneCount > 1) {
      for (const [index, paneId] of paneIds.entries()) {
        if (paneId === activePaneId) continue;
        next.push({
          id: `action:focus-pane:${paneId}`,
          group: "actions",
          label: t("commandCenter.focusColumn", { column: index + 1 }),
          description: t("commandCenter.presentationOnly"),
          keywords: `focus column pane ${index + 1}`,
          icon: "navigate",
          run: () => workspaceActions.activatePane(paneId),
        });
      }
      if (layout.kind === "split" && Math.abs(layout.ratio - 50) > 0.001) {
        next.push({
          id: "action:equalize-split",
          group: "actions",
          label: t("commandCenter.equalizeColumns"),
          description: t("commandCenter.layoutOnly"),
          keywords: "equalize reset split columns panes layout",
          icon: "split",
          run: () => workspaceActions.setSplitRatio(layout.id, 50),
        });
      }
    }

    return next;
  }, [
    activePane,
    activePaneId,
    activeSession,
    formatCapabilities,
    activeTab,
    capabilities,
    explorerVisible,
    layout,
    onToggleExplorer,
    rootSelectionInFlight,
    paneCount,
    paneIds,
    paneMap,
    t,
    workspaceActions,
    workspaceRoot,
  ]);
  const scopedItems = mode === "connections" ? connectionItems : items;
  const normalizedQuery = query.trim().toLocaleLowerCase();
  const filtered = useMemo(() => {
    const matches = scopedItems.filter((item) => (
      !normalizedQuery
      || `${item.label} ${item.description} ${item.keywords}`
        .toLocaleLowerCase()
        .includes(normalizedQuery)
    ));
    const connections = matches.filter((item) => item.group === "connections");
    const tabs = matches.filter((item) => item.group === "tabs").slice(0, 100);
    const routes = matches.filter((item) => item.group === "routes").slice(0, 32);
    const actions = matches.filter((item) => item.group === "actions");
    return [...connections, ...tabs, ...routes, ...actions];
  }, [normalizedQuery, scopedItems]);
  const selectedIndex = Math.min(highlighted, Math.max(filtered.length - 1, 0));
  const selected = filtered[selectedIndex] ?? null;

  useEffect(() => {
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (!isCommandCenterShortcut(event)) return;
      event.preventDefault();
      setOpen(true);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    setHighlighted(0);
  }, [normalizedQuery, open]);

  const execute = (item: CommandItem | null) => {
    if (!item) return;
    setOpen(false);
    setQuery("");
    // Native pickers can synchronously block the WebView event loop. Starting
    // the action in the next task lets React commit the closed dialog first,
    // so Quick Access cannot remain exposed behind the macOS sheet.
    window.setTimeout(item.run, 0);
  };
  const onInputKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      setOpen(false);
      return;
    }
    if (filtered.length === 0) return;
    const nextIndex = nextCommandCenterIndex(
      event.key,
      selectedIndex,
      filtered.length,
    );
    if (nextIndex !== null) {
      event.preventDefault();
      setHighlighted(nextIndex);
    } else if (event.key === "Enter") {
      event.preventDefault();
      execute(selected);
    }
  };
  const triggerTitle = (openingTab ? workbenchTabTitle(openingTab, t) : activeTab?.sourceName)
    ?? workspaceRoot?.displayName
    ?? t("commandCenter.emptyTitle");
  const triggerRoute = activeTab ? commandRouteLabel(activeTab.route, t)
    : openingTab?.kind === "opening"
      ? t(openingTab.failure !== null ? "workspace.openFailed" : "workspace.openingTab")
      : "";

  return (
    <Popover
      open={open}
      onOpenChange={(nextOpen) => {
        if (nextOpen && !open) setMode("all");
        setOpen(nextOpen);
      }}
      modal
      contentClassName="quick-input"
      ariaLabel={t("commandCenter.dialogLabel")}
      // The widget belongs to the Window, not to the control that opened it:
      // upstream draws it 6px under the top edge, centred, over the title bar.
      anchor={<span className="quick-input-anchor" aria-hidden="true" />}
      side="bottom"
      align="center"
      sideOffset={0}
      avoidCollisions={false}
      initialFocusRef={inputRef}
      onClosed={() => setQuery("")}
      trigger={(
        <button
          type="button"
          className={cx("command-center", open && "is-hidden")}
          title={triggerRoute
            ? t("commandCenter.triggerTitleWithRoute", {
              title: triggerTitle,
              route: triggerRoute,
            })
            : t("commandCenter.triggerTitle", { title: triggerTitle })}
          aria-label={t("commandCenter.ariaLabel", {
            title: triggerTitle,
            route: triggerRoute,
          })}
          aria-keyshortcuts="Meta+P"
        >
          <WorkbenchIcon name="search" />
          <span>{triggerTitle}</span>
        </button>
      )}
    >
      {mode === "connections" ? (
        <div className="quick-input__titlebar">
          <span className="quick-input__title">
            {t("commandCenter.groupConnections")}
          </span>
        </div>
      ) : null}
      <div className="quick-input__header">
        <div className="quick-input__filter">
          <input
            className="quick-input__input"
            ref={inputRef}
            value={query}
            role="combobox"
            aria-autocomplete="list"
            aria-controls={listboxId}
            aria-expanded="true"
            aria-activedescendant={selected ? `${listboxId}-${selected.id}` : undefined}
            placeholder={mode === "connections"
              ? t("commandCenter.connectionPlaceholder")
              : t("commandCenter.placeholder")}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={onInputKeyDown}
          />
        </div>
      </div>
      <div className="quick-input__list" id={listboxId} role="listbox">
        {filtered.length === 0 ? (
          <div className="quick-input__row is-empty" role="option" aria-disabled="true">
            <span className="quick-input__label">
              <span className="quick-input__name">
                {mode === "connections"
                  ? connectionsLoading
                    ? t("commandCenter.connectionsLoading")
                    : connectionRuntime?.status === "ready"
                      ? t("commandCenter.noConnectionPaths")
                      : t("commandCenter.connectionsUnavailable")
                  : t("commandCenter.noResults")}
              </span>
            </span>
          </div>
        ) : filtered.map((item, index) => {
          // The four groups arrive in order, so a group starts wherever the
          // previous row belonged to a different one. Its name is drawn on
          // that row; the list's own first row draws no hairline above it.
          const startsGroup = index === 0 || filtered[index - 1].group !== item.group;
          const group = t(groupLabels[item.group]);
          return (
            <button
              key={item.id}
              id={`${listboxId}-${item.id}`}
              type="button"
              role="option"
              tabIndex={-1}
              aria-selected={index === selectedIndex}
              aria-label={startsGroup
                ? t("commandCenter.optionInGroup", { label: item.label, group })
                : undefined}
              className={cx(
                "quick-input__row",
                startsGroup && index > 0 && "has-separator",
                index === selectedIndex && "is-focused",
              )}
              onPointerMove={() => setHighlighted(index)}
              onClick={() => execute(item)}
            >
              <span className="quick-input__icon" aria-hidden="true">
                <WorkbenchIcon name={item.icon} />
              </span>
              <span className="quick-input__label">
                <span className="quick-input__name">
                  <HighlightedText text={item.label} query={query} />
                </span>
                <span className="quick-input__description">
                  <HighlightedText text={item.description} query={query} />
                </span>
              </span>
              {startsGroup ? (
                <span className="quick-input__separator" aria-hidden="true">
                  {group}
                </span>
              ) : null}
            </button>
          );
        })}
      </div>
      <span className="quick-input__visible-count visually-hidden" aria-live="polite">
        {t("commandCenter.resultCount", { count: filtered.length })}
      </span>
    </Popover>
  );
}

/**
 * The matched run of a row's text, drawn bold. Shared by both pickers so one
 * query cannot look like two different matches depending on which one is open.
 */
export function HighlightedText({ text, query }: { text: string; query: string }) {
  const range = matchRange(text, query);
  if (!range) return <>{text}</>;
  return (
    <>
      {text.slice(0, range[0])}
      <span className="quick-input__highlight">{text.slice(range[0], range[1])}</span>
      {text.slice(range[1])}
    </>
  );
}

const groupLabels: Record<CommandGroup, MessageKey> = {
  connections: "commandCenter.groupConnections",
  tabs: "commandCenter.groupTabs",
  routes: "commandCenter.groupRoutes",
  actions: "commandCenter.groupActions",
};

type Translate = ReturnType<typeof useI18n>["t"];

function commandRouteLabel(route: InspectionRoute, t: Translate): string {
  if (route.root === "query") return t("nav.query");
  if (route.root === "revision") return t("nav.revision");
  if (route.root === "run") {
    if (route.page === "summary") return t("workspace.outlineRunSummary");
    if (route.page === "plans") return t("nav.plans");
    if (route.page === "query-scan-account") return t("nav.queryScanAccount");
    if (route.page === "results") return t("nav.results");
    return t("nav.arrow");
  }
  if (route.file.kind === "parquetFile") {
    switch (route.file.page.page) {
      case "overview": return t("nav.overview");
      case "schema": return t("nav.schema");
      case "schema-field": return t("nav.schema");
      case "row-groups": return t("nav.rowGroups");
      case "row-group": return t("workspace.outlineRowGroup", { rowGroup: route.file.page.rowGroup });
      case "column-chunk": return t("workspace.outlineColumnChunk", { column: route.file.page.column });
      case "page": return t("workspace.outlinePage", { ordinal: route.file.page.parquetPage });
      case "page-stored-payload": return t("pages.byteViewerStoredLayer");
    }
  }
  if (route.file.kind === "orcFile") {
    switch (route.file.page.page) {
      case "overview": return t("nav.overview");
      case "schema": return t("nav.schema");
      case "stripes": return t("orc.stripes");
      case "stripe": return t("orc.stripeLabel", { stripe: route.file.page.stripe });
      case "column": return t("orc.columnLabel", { column: route.file.page.column });
      case "stream": return t("orc.streamLabel", { stream: route.file.page.stream });
      case "stripe-streams": return t("orc.streamsTitle");
      case "stream-entries": return t(route.file.page.family === "rowIndex"
        ? "orc.rowIndexEntries"
        : "orc.bloomEntries");
      case "stream-stored-payload": return t("pages.byteViewerStoredLayer");
    }
  }
  if (route.file.kind === "avroFile") {
    switch (route.file.page.page) {
      case "overview": return t("nav.overview");
      case "header": return "Header";
      case "schema": return t("nav.schema");
      case "blocks": return "Data Blocks";
      case "block": return `Block ${route.file.page.block}`;
      case "block-stored-payload": return t("pages.byteViewerStoredLayer");
    }
  }
  if (route.file.kind === "csvFile") {
    return route.file.page.page === "overview" ? t("nav.overview") : "Read Contract";
  }
  if (BUILD_FORMAT_ICEBERG && route.file.kind === "icebergTable") {
    const page = route.file.page;
    // A member Route inside a file identity is named by the level it addresses;
    // everything else takes the one title its page and breadcrumb already use.
    return page.page === "file-identity" && page.within
      ? commandRouteLabel({ root: "file", file: { kind: "parquetFile", page: page.within } }, t)
      : icebergRouteTitle(page, t);
  }
  if (BUILD_FORMAT_DELTA && route.file.kind === "deltaTable") {
    const page = route.file.page;
    return (page.page === "active-file" || page.page === "cdf-file") && page.within
      ? commandRouteLabel({ root: "file", file: { kind: "parquetFile", page: page.within } }, t)
      : deltaRouteTitle(page, t);
  }
  if (BUILD_FORMAT_HUDI && route.file.kind === "hudiTable") {
    const page = route.file.page;
    return page.page === "active-base-file" && page.within
      ? commandRouteLabel({ root: "file", file: { kind: "parquetFile", page: page.within } }, t)
      : hudiRouteTitle(page, t);
  }
  if (route.file.kind !== "paimonTable") return t("nav.overview");
  switch (route.file.page.page) {
    case "overview": return t("nav.overview");
    case "snapshot": return t("paimon.snapshot");
    case "schema": return t("nav.schema");
    case "current-revision": return t("paimon.boundRevisionTitle");
    case "capabilities": return t("paimon.readerSupportTitle");
    case "data-files": return t("paimon.dataFileMembershipTitle");
    case "manifests": return t("paimon.manifestOccurrencesTitle");
    case "manifest": return t("paimon.manifestFile");
    case "manifest-entry": return t("paimon.entriesTitle");
    case "data-file": return route.file.page.within
      ? commandRouteLabel({ root: "file", file: { kind: "parquetFile", page: route.file.page.within } }, t)
      : t("paimon.dataFileTitle");
    case "layout": return t("paimon.physicalLayoutTitle");
    case "changelog": return t("paimon.changelogArtifactsTitle");
    case "index": return t("paimon.tableIndexesTitle");
    case "deletion-vector": return t("paimon.deletionVectorsTitle");
  }
}
