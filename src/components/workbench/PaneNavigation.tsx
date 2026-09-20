import {
  memo,
  useCallback,
  useEffect,
  useRef,
  type FocusEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from "react";
import { useI18n, type MessageKey } from "../../i18n";
import { BUILD_FORMAT_DELTA, BUILD_FORMAT_HUDI, BUILD_FORMAT_ICEBERG } from "../../buildSelection";
import type {
  AvroFileRoute,
  FileRoute,
  GenerationTabBinding,
  InspectionRoute,
  InspectionSessionBinding,
  OpeningTabBinding,
  PaneId,
  ParquetFileRoute,
  ParquetLevels,
  SchemaField,
  WorkspaceTabBinding,
} from "../../types";
import { deltaRouteTitle } from "../delta/DeltaStructureViews";
import { icebergRouteTitle } from "../iceberg/IcebergStructureViews";
import { hudiRouteTitle } from "../hudi/HudiStructureViews";
import {
  addressedParquetPage,
  avroRoute,
  icebergRoute,
  deltaRoute,
  hudiRoute,
  orcRoute,
  paimonRoute,
  parquetRoute,
  parquetRoutePage,
  routeForPaimonDataFileIdentity,
} from "../../workbench/inspectionRoute";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import { parquetColumnPath } from "../../workbench/parquetColumnPaths";
import {
  formatPaimonPartitionValues,
  paimonAccountPageLimit,
} from "../../workbench/paimonCurrentRevisionState";
import { findSchemaTrace } from "../../workbench/schemaTrace";
import { parquetPageKindLabel } from "../parquet/ParquetDetailInspector";
import {
  DropdownMenu,
  DropdownMenuItem,
  DropdownMenuSeparator,
} from "../overlays/DropdownMenu";
import {
  DraggableWorkspaceGroup,
  SortableWorkspaceTab,
} from "./WorkspaceTabDnd";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import {
  useWorkbenchActions,
  useWorkbenchPane,
} from "./WorkbenchProjectionContext";
import { StructuralQuickNavigation } from "./StructuralQuickNavigation";
import { tabStripWheelDelta } from "./tabStripWheel";
import { workbenchTabTitle } from "./workbenchTabPresentation";
import { generationPhaseLabelKey } from "../generator/generationPresentation";
import { Spinner } from "../primitives/Spinner";
import { cx } from "../../shared/classNames";
import { copyTextToClipboard } from "../../shared/clipboard";
import { NO_TEXT_SELECTION_ATTRIBUTE } from "../../shared/textSelection";
import { useContextMenu } from "../overlays/ContextMenu";
import {
  elementContextMenuAnchor,
  isContextMenuKey,
  pointerContextMenuAnchor,
  type ContextMenuAnchor,
} from "../overlays/contextMenuModel";
import {
  routeBarContextMenuEntries,
  tabBarContextMenuEntries,
  tabContextMenuEntries,
} from "./workbenchContextMenus";
import {
  isRequestableCallability,
  useFormatCapabilities,
  type FormatCapabilities,
} from "../../formats/frontend";

export const PaneNavigation = memo(function PaneNavigation({
  onNavigate,
}: {
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const {
    pane,
    paneIndex,
    runningSessionId,
    otherPaneId,
  } = useWorkbenchPane();
  const workspaceActions = useWorkbenchActions();
  const session = pane.activeSession;
  const generation = pane.activeGeneration;
  // The strip's own actions act on whichever Tab is active, Session-bound or
  // not; only the Session-specific ones below ask which kind it is.
  const activeTab = pane.tabs.find((tab) => tab.tabId === pane.activeTabId) ?? null;
  const tabStripRef = useTabStripWheelScrolling();
  const holdFocusedTab = useTabReplacementFocus(pane.tabs, pane.activeTabId);
  const showContextMenu = useContextMenu();
  const canCloseTab = (candidate: WorkspaceTabBinding) => (
    !workbenchTabCloseDisabled(candidate, runningSessionId)
  );
  // Upstream's `onTabContextMenu` (editorTabsControl.ts): the menu is the Tab's
  // own, and `onHide` refocuses the active group — here the Tab that was asked
  // or, once Close has removed it, whichever Tab the Pane selected instead.
  const openTabContextMenu = (
    tab: WorkspaceTabBinding,
    anchor: ContextMenuAnchor,
    selectFirst: boolean,
  ) => {
    showContextMenu({
      anchor,
      selectFirst,
      label: t("contextMenu.tabAria", { name: workbenchTabTitle(tab, t) }),
      returnFocusTo: () => document.getElementById(inspectionTabId(tab.tabId))
        ?? selectedWorkbenchTabElement(pane.id),
      entries: tabContextMenuEntries({
        tab,
        tabs: pane.tabs,
        paneId: pane.id,
        otherPaneId,
        canClose: canCloseTab,
        actions: workspaceActions,
        copyText: copyTextToClipboard,
        t,
      }),
    });
  };
  // The strip beside the Tabs is the group's own menu (multiEditorTabsControl.ts).
  const openTabBarContextMenu = (anchor: ContextMenuAnchor) => {
    showContextMenu({
      anchor,
      label: t("contextMenu.tabBarAria"),
      returnFocusTo: () => selectedWorkbenchTabElement(pane.id),
      entries: tabBarContextMenuEntries({
        activeTab,
        tabs: pane.tabs,
        paneId: pane.id,
        actions: workspaceActions,
        t,
      }),
    });
  };

  return (
    <div className="pane-managed-navigation">
      <DraggableWorkspaceGroup
        paneId={pane.id}
        title={activeTab ? workbenchTabTitle(activeTab, t) : t("workspace.emptyColumn")}
        count={pane.tabs.length}
      >
        {({ ref: groupRef, dragging: groupDragging }) => (
      <div
        className={cx("pane-tab-bar", groupDragging && "is-group-dragging")}
        onContextMenu={(event) => {
          event.preventDefault();
          openTabBarContextMenu(pointerContextMenuAnchor(event));
        }}
      >
        <div
          ref={tabStripRef}
          className="pane-local-tabs"
          role="tablist"
          aria-label={t("workspace.columnTabsAria", { column: paneIndex + 1 })}
          onFocus={holdFocusedTab}
        >
          {pane.tabs.map((tab, index) => (
            <WorkbenchTab
              key={tab.tabId}
              tab={tab}
              tabs={pane.tabs}
              index={index}
              active={tab.tabId === pane.activeTabId}
              closeDisabled={workbenchTabCloseDisabled(tab, runningSessionId)}
              paneId={pane.id}
              onActivate={() => workspaceActions.activateTab(pane.id, tab.tabId)}
              onMove={(targetIndex) => (
                workspaceActions.moveTab(tab.tabId, pane.id, targetIndex)
              )}
              onActivateTab={(tabId) => workspaceActions.activateTab(pane.id, tabId)}
              onClose={() => void workspaceActions.closeTab(tab.tabId)}
              onContextMenu={(anchor, selectFirst) => openTabContextMenu(tab, anchor, selectFirst)}
            />
          ))}
        </div>
        {/* Empty strip space is the group drag handle, as in Code-OSS. Keeping
          * it a sibling of the tablist — rather than a layer over it — avoids
          * nesting tabs inside a draggable role. Keyboard users move a group
          * through the split and move-to-column actions beside it. */}
        <div
          ref={groupRef}
          className="pane-tab-bar__group-handle"
          title={t("workspace.moveGroup", { column: paneIndex + 1 })}
          aria-hidden="true"
        />
        {activeTab && (
          <div className="pane-tab-bar__actions">
            {(pane.tabs.length > 1 || session?.tab.kind === "file") && (
              <DropdownMenu
                label={t("workspace.moreActions")}
                contentClassName="pane-tab-overflow"
                trigger={(
                  <button
                    type="button"
                    className="pane-tab-overflow__trigger"
                    aria-label={t("workspace.moreActions")}
                    title={t("workspace.moreActions")}
                  >
                    <WorkbenchIcon name="more" />
                  </button>
                )}
              >
                {pane.tabs.length > 1 && pane.tabs.map((tab) => {
                  const title = workbenchTabTitle(tab, t);
                  const active = tab.tabId === pane.activeTabId;
                  return (
                    <DropdownMenuItem
                      key={tab.tabId}
                      className={cx("pane-tab-overflow__item", active && "is-active")}
                      onSelect={() => workspaceActions.activateTab(pane.id, tab.tabId)}
                    >
                      <span aria-hidden="true"><TabGlyph tab={tab} /></span>
                      <strong>{title}</strong>
                      {active && <i aria-hidden="true"><WorkbenchIcon name="check" /></i>}
                    </DropdownMenuItem>
                  );
                })}
                {pane.tabs.length > 1 && session?.tab.kind === "file" && (
                  <DropdownMenuSeparator className="pane-tab-overflow__separator" />
                )}
                {session?.tab.kind === "file" && (
                  <DropdownMenuItem
                    className="pane-tab-overflow__item is-action"
                    disabled={false}
                    onSelect={() => void workspaceActions.openLatestRevision(
                      session.tab.tabId,
                      "other-column",
                    )}
                  >
                    <span aria-hidden="true"><WorkbenchIcon name="split" /></span>
                    <strong>{t("workspace.openLatestOther")}</strong>
                  </DropdownMenuItem>
                )}
              </DropdownMenu>
            )}
            {session?.tab.kind === "file" && (
              <>
                <button
                  type="button"
                  disabled={false}
                  aria-label={t("workspace.openLatest")}
                  title={t("workspace.openLatestCurrentHelp")}
                  onClick={() => void workspaceActions.openLatestRevision(
                    session.tab.tabId,
                    "current",
                  )}
                >
                  <WorkbenchIcon name="refresh" />
                </button>
              </>
            )}
            {pane.tabs.length > 1 ? (
              <button
                type="button"
                aria-label={t("workspace.splitRight")}
                title={t("workspace.splitRight")}
                onClick={() => workspaceActions.splitTab(
                  activeTab.tabId,
                  pane.id,
                  "right",
                )}
              >
                <WorkbenchIcon name="split" />
              </button>
            ) : otherPaneId ? (
              <button
                type="button"
                aria-label={t("workspace.moveToOtherColumn")}
                title={t("workspace.moveToOtherColumn")}
                onClick={() => workspaceActions.moveTab(activeTab.tabId, otherPaneId)}
              >
                <WorkbenchIcon name="move" />
              </button>
            ) : null}
          </div>
        )}
      </div>
        )}
      </DraggableWorkspaceGroup>
      {session ? (
        <SessionNavigation
          session={session}
          onNavigate={onNavigate}
        />
      ) : generation ? (
        <GenerationNavigation tab={generation} />
      ) : activeTab?.kind === "opening" ? (
        <OpeningNavigation tab={activeTab} />
      ) : <div className="pane-empty-breadcrumb" />}
    </div>
  );
});

/**
 * Returns focus to whatever replaced the Tab that had it.
 *
 * Publication swaps an Opening Tab's slot for its File Tab, so the button
 * holding focus unmounts and no successor claims it: a keyboard reader who
 * tabbed to a slow Open and waited is dropped at the top of the document the
 * moment it succeeds. The strip already restores focus across a reorder and
 * across roving arrow keys, so this is the one transition it did not cover.
 *
 * Guarded on `document.body` actually holding focus, which is what a lost
 * focus looks like and what a reader who moved on does not — so it can only
 * ever recover focus, never steal it. Closing the focused Tab lands in the
 * same guard and is recovered the same way.
 */
function useTabReplacementFocus(
  tabs: readonly WorkspaceTabBinding[],
  activeTabId: string | null,
) {
  const held = useRef<string | null>(null);
  const hold = useCallback((event: FocusEvent<HTMLDivElement>) => {
    held.current = event.target instanceof Element
      ? event.target.closest("[data-workspace-tab]")?.getAttribute("data-workspace-tab") ?? null
      : null;
  }, []);
  useEffect(() => {
    const previous = held.current;
    if (previous === null || tabs.some((tab) => tab.tabId === previous)) return;
    held.current = null;
    if (typeof document === "undefined" || document.activeElement !== document.body) return;
    if (activeTabId === null) return;
    document.getElementById(inspectionTabId(activeTabId))?.focus();
  }, [tabs, activeTabId]);
  return hold;
}

/**
 * Upstream gives the Tab strip a `ScrollableElement` with `scrollYToX`, so a
 * vertical wheel over an overflowing strip scrolls it sideways. React's
 * `onWheel` is registered passive and so cannot claim the gesture from the
 * page; the native listener has to be attached with `passive: false`.
 */
function useTabStripWheelScrolling() {
  const strip = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    const element = strip.current;
    if (!element) return;
    const onWheel = (event: WheelEvent) => {
      const delta = tabStripWheelDelta({
        deltaX: event.deltaX,
        deltaY: event.deltaY,
        overflowing: element.scrollWidth > element.clientWidth,
      });
      if (delta === null) return;
      element.scrollLeft += delta;
      event.preventDefault();
    };
    element.addEventListener("wheel", onWheel, { passive: false });
    return () => element.removeEventListener("wheel", onWheel);
  }, []);
  return strip;
}

/**
 * The route strip of an Opening Tab. One crumb: the source being read, with no
 * Quick Navigation, because nothing inside it is addressable until it publishes.
 *
 * The `<ol>/<li>` and the tone class are not decoration. `--breadcrumb-tone` is
 * defined only by the `.structural-breadcrumbs .is-tone-*` rules and consumed
 * with no fallback, so a crumb without one draws in inherited grey and then
 * changes colour the instant the Session lands in the same slot — while every
 * other surface has already been calling this Open a file.
 */
function OpeningNavigation({ tab }: { tab: OpeningTabBinding }) {
  const { t } = useI18n();
  return (
    <RouteBar tab={tab}>
      <div className="session-route-bar">
        <nav className="structural-breadcrumbs" aria-label={t("workspace.breadcrumbAria")}>
          <ol>
            <li>
              <span className="structural-breadcrumbs__item is-tone-file" aria-current="page">
                <span className="structural-breadcrumbs__item-icon">
                  <WorkbenchIcon name={tab.target.targetKind ? targetKindIcon[tab.target.targetKind] : "dataFile"} />
                </span>
                <span
                  className="structural-breadcrumbs__item-label"
                  title={tab.target.sourcePath ?? undefined}
                >
                  {workbenchTabTitle(tab, t)}
                </span>
              </span>
              <span className="structural-breadcrumbs__separator" aria-hidden="true">
                <WorkbenchIcon name="chevron" />
              </span>
            </li>
          </ol>
        </nav>
      </div>
    </RouteBar>
  );
}

/**
 * The route strip of a generation Tab. A generation has one address — the
 * folder it creates — so the strip states that address and where the walk
 * is, and offers no Quick Navigation: there is nowhere inside it to go.
 */
function GenerationNavigation({ tab }: { tab: GenerationTabBinding }) {
  const { t } = useI18n();
  return (
    <RouteBar tab={tab}>
      <div className="session-route-bar">
        <nav className="structural-breadcrumbs" aria-label={t("workspace.breadcrumbAria")}>
          <ol>
            <li>
              <span
                className="structural-breadcrumbs__item is-tone-generation"
                aria-current="page"
              >
                <span className="structural-breadcrumbs__item-icon">
                  <WorkbenchIcon name="generator" />
                </span>
                <span className="structural-breadcrumbs__item-label" title={tab.snapshot.destinationDisplayPath}>
                  {tab.snapshot.directoryName}
                </span>
              </span>
              <span className="structural-breadcrumbs__separator" aria-hidden="true">
                <WorkbenchIcon name="chevron" />
              </span>
            </li>
            <li>
              <span className="structural-breadcrumbs__item is-tone-generation">
                <span className="structural-breadcrumbs__item-label">
                  {t(generationPhaseLabelKey(tab.snapshot.phase))}
                </span>
              </span>
              <span className="structural-breadcrumbs__separator" aria-hidden="true">
                <WorkbenchIcon name="chevron" />
              </span>
            </li>
          </ol>
        </nav>
      </div>
    </RouteBar>
  );
}

function WorkbenchTab({
  tab,
  tabs,
  index,
  active,
  closeDisabled,
  paneId,
  onActivate,
  onMove,
  onActivateTab,
  onClose,
  onContextMenu,
}: {
  tab: WorkspaceTabBinding;
  tabs: readonly WorkspaceTabBinding[];
  index: number;
  active: boolean;
  closeDisabled: boolean;
  paneId: PaneId;
  onActivate(): void;
  onMove(targetIndex: number): void;
  onActivateTab(tabId: string): void;
  onClose(): void;
  onContextMenu(anchor: ContextMenuAnchor, selectFirst: boolean): void;
}) {
  const { formats, t } = useI18n();
  const element = useRef<HTMLDivElement | null>(null);
  // The Tab's element already belongs to the sortable, which hands its setter
  // to the render prop. Keeping that setter in a box and binding one stable
  // callback lets the reveal below read the same element without React
  // detaching and reattaching the sortable on every render.
  const sortableElement = useRef<((node: Element | null) => void) | null>(null);
  const bindElement = useCallback((node: HTMLDivElement | null) => {
    element.current = node;
    sortableElement.current?.(node);
  }, []);
  // Upstream reveals the active Tab on every layout, so activating a Tab the
  // strip has scrolled past brings it back into view instead of leaving the
  // Pane showing a Tab that is not the one it is rendering.
  useEffect(() => {
    if (!active || typeof window === "undefined") return;
    const node = element.current;
    if (!node || typeof node.scrollIntoView !== "function") return;
    node.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [active]);
  const title = workbenchTabTitle(tab, t);
  const fact = (label: MessageKey, value: string) => t("workspace.tabTooltipFact", {
    label: t(label),
    value,
  });
  const tooltip = tab.kind === "opening"
    ? [title, t(tab.failure !== null ? "workspace.openFailed" : "workspace.openingTab"), tab.failure].filter(Boolean).join("\n")
    : tab.kind === "generation"
    ? [
        title,
        tab.snapshot.destinationDisplayPath,
        fact("generator.task", t(generationPhaseLabelKey(tab.snapshot.phase))),
        t("generator.taskScope", {
          scale: tab.snapshot.scaleFactor,
          tables: formats.number(tab.snapshot.tables.length),
          formats: formats.number(tab.snapshot.formats.length),
        }),
      ].join("\n")
    : [
        title,
        tab.sourcePath,
        fact("workspace.targetRevision", tab.sourceRevision),
        fact("overview.fileSize", formats.bytes(tab.fileSize)),
        fact("workspace.modifiedAt", formats.sourceDateTime(tab.modifiedAt)),
        fact("workspace.openedAt", formats.sourceDateTime(tab.openedAt)),
      ].join("\n");
  return (
    <SortableWorkspaceTab
      tabId={tab.tabId}
      paneId={paneId}
      index={index}
      title={title}
    >
      {({ ref, handleRef, dragHandleProps, dragging, dropTarget }) => {
        sortableElement.current = ref;
        return (
          <div
            ref={bindElement}
            onContextMenu={(event) => {
              // Upstream registers the Tab's listener in the capture phase so
              // the strip's never sees this click (multiEditorTabsControl.ts).
              event.preventDefault();
              event.stopPropagation();
              onContextMenu(pointerContextMenuAnchor(event), false);
            }}
            data-workspace-tab={tab.tabId}
            data-workspace-tab-pane={paneId}
            data-workspace-tab-index={index}
            data-workspace-tab-title={title}
            className={cx(
              "workbench-tab",
              active && "is-active",
              dragging && "is-dragging",
              dropTarget && "is-drop-target",
            )}
          >
            <button
              ref={handleRef}
              {...dragHandleProps}
              type="button"
              role="tab"
              id={inspectionTabId(tab.tabId)}
              aria-controls={inspectionPanelId(tab.tabId)}
              aria-selected={active}
              aria-busy={(tab.kind === "opening" && tab.failure === null)
                || (tab.kind === "file" && tab.queryProgress) ? true : undefined}
              aria-keyshortcuts="ArrowLeft ArrowRight Home End Alt+Shift+ArrowLeft Alt+Shift+ArrowRight"
              tabIndex={active ? 0 : -1}
              title={tooltip}
              onClick={onActivate}
              onKeyDown={(event) => {
                if (isContextMenuKey(event)) {
                  event.preventDefault();
                  onContextMenu(elementContextMenuAnchor(event.currentTarget), true);
                  return;
                }
                if (
                  event.altKey
                  && event.shiftKey
                  && (event.key === "ArrowLeft" || event.key === "ArrowRight")
                ) {
                  event.preventDefault();
                  onMove(index + (event.key === "ArrowLeft" ? -1 : 1));
                  window.requestAnimationFrame(() => {
                    document.getElementById(inspectionTabId(tab.tabId))?.focus();
                  });
                  return;
                }
                const nextIndex = nextWorkbenchTabIndex(event.key, index, tabs.length);
                if (nextIndex === null) return;
                event.preventDefault();
                const nextTab = tabs[nextIndex];
                onActivateTab(nextTab.tabId);
                document.getElementById(inspectionTabId(nextTab.tabId))?.focus();
              }}
            >
              <span className="workbench-tab__icon" aria-hidden="true"><TabGlyph tab={tab} /></span>
              {/* The spinner that stands in for this Tab's glyph is decorative
                * in both its own markup and its wrapper's, so the Tab's name is
                * all a screen reader gets — and it is the same name the Tab will
                * still have once the Session is published. */}
              {tab.kind === "opening" && tab.failure === null && (
                <span className="visually-hidden">{t("workspace.openingTab")}</span>
              )}
              <span className="workbench-tab__name">{title}</span>
              {tab.hasError && (
                <span
                  className="workbench-tab__error"
                  aria-label={t("workspace.tabHasError")}
                  title={t("workspace.tabHasError")}
                >
                  <WorkbenchIcon name="error" />
                </span>
              )}
              {tab.kind === "file" && tab.duplicateOrdinal > 1 && (
                <span className="workbench-tab__duplicate">#{tab.duplicateOrdinal}</span>
              )}
            </button>
            <button
              type="button"
              className="workbench-tab__close"
              aria-label={tab.kind === "opening" && tab.failure === null
                ? t("workspace.cancelOpeningTab", { name: title })
                : t("workspace.closeTab", { name: title })}
              disabled={closeDisabled}
              // A disabled Cancel on an Opening Tab is not a busy read — nothing
              // has been read yet. Reusing the Session copy told the reader to
              // wait for a read to finish while the same button announced itself
              // as "Cancel opening".
              title={!closeDisabled ? undefined
                : tab.kind === "opening" ? t("workspace.openCancelUnavailable")
                : t("workspace.closeBusy")}
              onClick={(event) => {
                event.stopPropagation();
                onClose();
              }}
            >
              <WorkbenchIcon name="close" />
            </button>
          </div>
        );
      }}
    </SortableWorkspaceTab>
  );
}

/**
 * Whether the strip refuses to close a Tab right now: one already closing, one
 * whose Session owns the running query, or an Open that cannot yet be asked to
 * stop. The ✕ and the context menu read this together, so the two cannot
 * disagree about the same Tab.
 */
export function workbenchTabCloseDisabled(
  tab: WorkspaceTabBinding,
  runningSessionId: string | null,
): boolean {
  return tab.closing
    || ((tab.kind === "file" || tab.kind === "run") && tab.sessionId === runningSessionId)
    || (tab.kind === "opening" && tab.failure === null && !tab.cancellable);
}

export function nextWorkbenchTabIndex(
  key: string,
  currentIndex: number,
  tabCount: number,
): number | null {
  if (tabCount <= 0 || currentIndex < 0 || currentIndex >= tabCount) return null;
  switch (key) {
    case "ArrowLeft":
      return (currentIndex - 1 + tabCount) % tabCount;
    case "ArrowRight":
      return (currentIndex + 1) % tabCount;
    case "Home":
      return 0;
    case "End":
      return tabCount - 1;
    default:
      return null;
  }
}

type Translate = ReturnType<typeof useI18n>["t"];

function TabGlyph({ tab }: { tab: WorkspaceTabBinding }) {
  if (tab.kind === "file" && tab.queryProgress) return <Spinner />;
  if (tab.kind === "opening") return tab.failure !== null
    ? <WorkbenchIcon name={tab.target.targetKind ? targetKindIcon[tab.target.targetKind] : "dataFile"} />
    : tab.attempt?.snapshot?.status === "queued" ? <span className="opening-queued-icon" /> : <Spinner />;
  if (tab.kind === "generation") return <WorkbenchIcon name="generator" />;
  if (tab.kind === "run") return <WorkbenchIcon name="run" />;
  return <WorkbenchIcon name={targetKindIcon[tab.targetKind]} />;
}

function SessionNavigation({
  session,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  onNavigate(route: InspectionRoute): void;
}) {
  return (
    <RouteBar tab={session.tab} route={session.route} onNavigate={onNavigate}>
      <div className="session-route-bar">
        <Breadcrumbs session={session} onNavigate={onNavigate} />
      </div>
    </RouteBar>
  );
}

/**
 * The Route strip, and the menu a right-click on it opens (ADR-0118).
 *
 * Every Tab kind's strip is wrapped in this one component, so the menu belongs
 * to the whole bar rather than to the crumbs: right-clicking the empty space
 * past the last crumb is still asking about the Tab whose route that is.
 */
function RouteBar({
  tab,
  route = null,
  onNavigate = null,
  children,
}: {
  tab: WorkspaceTabBinding;
  route?: InspectionRoute | null;
  onNavigate?: ((route: InspectionRoute) => void) | null;
  children: ReactNode;
}) {
  const { t } = useI18n();
  const { pane } = useWorkbenchPane();
  const showContextMenu = useContextMenu();
  const open = (
    anchor: ContextMenuAnchor,
    source: Element | null,
    selectFirst: boolean,
  ) => {
    showContextMenu({
      anchor,
      selectFirst,
      label: t("contextMenu.routeBarAria", { name: workbenchTabTitle(tab, t) }),
      // The crumb that was asked, or — for the bar's own space — the Tab this
      // route belongs to, which is where a reader would look next anyway.
      returnFocusTo: () => source ?? selectedWorkbenchTabElement(pane.id),
      entries: routeBarContextMenuEntries({
        tab,
        route,
        onNavigate,
        copyText: copyTextToClipboard,
        t,
      }),
    });
  };
  return (
    <div
      className="session-navigation"
      {...{ [NO_TEXT_SELECTION_ATTRIBUTE]: "" }}
      onContextMenu={(event: ReactMouseEvent<HTMLDivElement>) => {
        event.preventDefault();
        open(
          pointerContextMenuAnchor(event),
          event.target instanceof Element ? event.target.closest("button") : null,
          false,
        );
      }}
      onKeyDown={(event: ReactKeyboardEvent<HTMLDivElement>) => {
        if (!isContextMenuKey(event) || !(event.target instanceof HTMLElement)) return;
        event.preventDefault();
        open(elementContextMenuAnchor(event.target), event.target, true);
      }}
    >
      {children}
    </div>
  );
}

interface BreadcrumbItem {
  key: string;
  label: string;
  tone:
    | "file"
    | "schema"
    | "manifest"
    | "data-file"
    | "row-group"
    | "column-chunk"
    | "page"
    | "query"
    | "revision"
    | "run";
  route?: InspectionRoute;
}

function Breadcrumbs({
  session,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const formatCapabilities = useFormatCapabilities();
  const items = breadcrumbItems(session, t);
  const currentRouteAvailable = breadcrumbRouteAvailable(
    session,
    session.route,
    formatCapabilities,
  );
  return (
    <nav className="structural-breadcrumbs" aria-label={t("workspace.breadcrumbAria")}>
      <ol>
      {items.map((item, index) => {
          const current = index === items.length - 1;
          const route = item.route && breadcrumbRouteAvailable(
            session,
            item.route,
            formatCapabilities,
          )
            ? item.route
            : undefined;
          const content = (
            <>
              <span className="structural-breadcrumbs__item-icon">
                <WorkbenchIcon name={breadcrumbIcon(item.tone, session)} />
              </span>
              <span
                className="structural-breadcrumbs__item-label"
                title={item.label}
              >
                {item.label}
              </span>
            </>
          );
          return (
            <li key={item.key}>
              {current && currentRouteAvailable ? (
                <StructuralQuickNavigation
                  session={session}
                  onNavigate={onNavigate}
                  renderTrigger={(open) => (
                    <button
                      type="button"
                      className={`structural-breadcrumbs__item is-tone-${item.tone}`}
                      aria-current="page"
                      aria-expanded={open}
                      aria-label={t("workspace.structureNavigationAria", {
                        name: workbenchTabTitle(session.tab, t),
                      })}
                    >
                      {content}
                    </button>
                  )}
                />
              ) : !route ? (
                <span
                  className={`structural-breadcrumbs__item is-tone-${item.tone}`}
                  {...(current ? { "aria-current": "page" as const } : {})}
                >
                  {content}
                </span>
              ) : (
                <button
                  type="button"
                  className={`structural-breadcrumbs__item is-tone-${item.tone}`}
                  onClick={() => onNavigate(route)}
                >
                  {content}
                </button>
              )}
              <span className="structural-breadcrumbs__separator" aria-hidden="true">
                <WorkbenchIcon name="chevron" />
              </span>
            </li>
          );
        })}
      </ol>
    </nav>
  );
}

/**
 * A frozen format selection can leave a retained historical Route visible
 * while its owning implementation is absent from this build. Breadcrumbs
 * still name that ancestry, but must not offer a navigation target that the
 * Editor cannot present. Revision, Run, Query, and formats outside #248's
 * managed boundary retain their existing Workbench-owned behavior.
 */
function breadcrumbRouteAvailable(
  session: InspectionSessionBinding,
  route: InspectionRoute,
  formatCapabilities: FormatCapabilities,
): boolean {
  if (route.root !== "file") return true;
  if (
    session.data.targetKind !== "parquetFile"
    && session.data.targetKind !== "paimonTable"
  ) return true;
  return isRequestableCallability(formatCapabilities.projectRoute(route.file).required.callability);
}

function breadcrumbIcon(
  tone: BreadcrumbItem["tone"],
  session: InspectionSessionBinding,
): WorkbenchIconName {
  switch (tone) {
    case "file":
      return targetKindIcon[session.data.targetKind];
    case "schema":
      return "schema";
    case "manifest":
      return "manifest";
    case "data-file":
      return "dataFile";
    case "row-group":
      return "rowGroup";
    case "column-chunk":
      return "columnChunk";
    case "page":
      return "page";
    case "query":
      return "query";
    // The Revision is what the Session can prove about its source, so it wears
    // the evidence mark rather than the target's own emblem — the crumb beside
    // it already carries that (ADR-0109).
    case "revision":
      return "evidence";
    case "run":
      return "run";
  }
}

function breadcrumbItems(
  session: InspectionSessionBinding,
  t: Translate,
): BreadcrumbItem[] {
  const route = session.route;
  if (session.tab.kind === "run" && route.root === "run") {
    const runRoot: InspectionRoute = { root: "run", page: "summary" };
    const items: BreadcrumbItem[] = [{
      key: "run",
      label: workbenchTabTitle(session.tab, t),
      tone: "run",
      route: runRoot,
    }];
    if (route.page !== "summary") {
      const labels = {
        plans: t("nav.plans"),
        "query-scan-account": t("nav.queryScanAccount"),
        results: t("nav.results"),
        arrow: t("nav.arrow"),
      };
      items.push({ key: route.page, label: labels[route.page], tone: "run" });
    }
    return items;
  }

  const fileRoot: InspectionRoute = {
    root: "file",
    file: session.data.targetKind === "paimonTable"
      ? paimonRoute({ page: "overview" })
      : session.data.targetKind === "icebergTable"
        ? icebergRoute({ page: "overview" })
      : session.data.targetKind === "deltaTable"
        ? deltaRoute({ page: "overview" })
      : session.data.targetKind === "hudiTable"
        ? hudiRoute({page:"overview"})
      : session.data.targetKind === "orcFile"
        ? { kind: "orcFile", page: { page: "overview" } }
        : session.data.targetKind === "avroFile"
          ? { kind: "avroFile", page: { page: "overview" } }
          : session.data.targetKind === "csvFile"
            ? { kind: "csvFile", page: { page: "overview" } }
            : parquetRoute({ page: "overview" }),
  };
  const items: BreadcrumbItem[] = [
    { key: "source", label: session.tab.sourceName, tone: "file", route: fileRoot },
  ];
  if (route.root === "query") {
    return [...items, {
      key: "query",
      label: t("workspace.rootQuery"),
      tone: "query",
    }];
  }
  // `source › Revision`, the same shape as `source › Query`: a root beside the
  // file rather than a level inside it (ADR-0109).
  if (route.root === "revision") {
    return [...items, {
      key: "revision",
      label: t("workspace.rootRevision"),
      tone: "revision",
    }];
  }
  if (route.root === "run") return items;

  if (session.data.targetKind === "paimonTable") {
    return paimonBreadcrumbItems(session, route, items, t);
  }
  if (BUILD_FORMAT_ICEBERG && session.data.targetKind === "icebergTable") {
    return icebergBreadcrumbItems(session, route, items, t);
  }
  if (BUILD_FORMAT_DELTA && session.data.targetKind === "deltaTable") {
    if (route.file.kind !== "deltaTable" || route.file.page.page === "overview") return items;
    const page = route.file.page;
    // One label source with the page heading, so a Route cannot read two ways
    // depending on which band names it.
    const label = page.page === "active-file" || page.page === "cdf-file"
      ? page.fileName ?? deltaRouteTitle(page, t)
      : deltaRouteTitle(page, t);
    const base = [...items, { key: `delta-${page.page}`, label, tone: page.page.includes("file") ? "data-file" as const : "manifest" as const }];
    if ((page.page === "active-file" || page.page === "cdf-file") && page.within) return [...base, ...parquetLevelBreadcrumbItems(page.within, session.data.nested ?? { rowGroups: [], rowGroupOffset: 0, rowGroupLimit: 0, rowGroupTotal: 0, columnPaths: {}, columnChunks: {}, pages: {} }, (within) => deltaRoute({ ...page, within }), t)];
    return base;
  }
  if(BUILD_FORMAT_HUDI&&session.data.targetKind==="hudiTable"){if(route.file.kind!=="hudiTable"||route.file.page.page==="overview")return items;const p=route.file.page,label=p.page==="active-base-file"?p.fileName??hudiRouteTitle(p,t):hudiRouteTitle(p,t);const base=[...items,{key:`hudi-${p.page}`,label,tone:p.page.includes("base-file")?"data-file"as const:"manifest"as const}];return p.page==="active-base-file"&&p.within?[...base,...parquetLevelBreadcrumbItems(p.within,session.data.nested??{rowGroups:[],rowGroupOffset:0,rowGroupLimit:0,rowGroupTotal:0,columnPaths:{},columnChunks:{},pages:{}},within=>hudiRoute({...p,within}),t)]:base}
  if (session.data.targetKind === "orcFile") {
    if (route.file.kind !== "orcFile" || route.file.page.page === "overview") return items;
    const page = route.file.page;
    if (page.page === "schema") {
      return [...items, { key: "schema", label: t("nav.schema"), tone: "schema" }];
    }
    const stripe = "stripe" in page ? page.stripe : null;
    const stream = page.page === "stream" || page.page === "stream-stored-payload"
      ? Object.values(session.data.streams)
        .flatMap((window) => window.items)
        .find((item) => (
          item.stripeOrdinal === page.stripe
          && item.streamOrdinal === page.stream
        ))
      : undefined;
    const column = page.page === "column" ? page.column : stream?.columnId;
    return [
      ...items,
      {
        key: "stripes",
        label: t("orc.stripes"),
        tone: "row-group",
        route: { root: "file", file: orcRoute({ page: "stripes" }) },
      },
      ...(stripe === null ? [] : [{
        key: `stripe-${stripe}`,
        label: t("orc.stripeLabel", { stripe }),
        tone: "row-group" as const,
        route: { root: "file" as const, file: orcRoute({ page: "stripe", stripe }) },
      }]),
      ...(column === undefined ? [] : [{
        key: `column-${column}`,
        label: t("orc.columnLabel", { column }),
        tone: "column-chunk" as const,
        route: {
          root: "file" as const,
          file: orcRoute({ page: "column", stripe: stripe ?? 0, column }),
        },
      }]),
      ...(page.page === "stream" || page.page === "stream-stored-payload" ? [{
        key: `stream-${page.stream}`,
        label: t("orc.streamLabel", { stream: page.stream }),
        tone: "page" as const,
        route: page.page === "stream-stored-payload"
          ? {
              root: "file" as const,
              file: orcRoute({
                page: "stream",
                stripe: page.stripe,
                stream: page.stream,
              }),
            }
          : undefined,
      }] : []),
      ...(page.page === "stream-stored-payload" ? [{
        key: `stream-stored-${page.stream}`,
        label: t("pages.byteViewerStoredLayer"),
        tone: "page" as const,
      }] : []),
    ];
  }
  if (session.data.targetKind === "avroFile") {
    if (route.file.kind !== "avroFile" || route.file.page.page === "overview") return items;
    const page = route.file.page;
    if (page.page === "block-stored-payload") {
      return [...items, {
        ...avroBreadcrumbItem({ page: "block", block: page.block }, t),
        route: {
          root: "file" as const,
          file: avroRoute({ page: "block", block: page.block }),
        },
      }, {
        key: `avro-block-stored-${page.block}`,
        label: t("pages.byteViewerStoredLayer"),
        tone: "page" as const,
      }];
    }
    return [...items, avroBreadcrumbItem(page, t)];
  }
  if (session.data.targetKind === "csvFile") {
    if (route.file.kind !== "csvFile" || route.file.page.page === "overview") return items;
    return [...items, { key: "csv-contract", label: t("csv.readContract"), tone: "schema" }];
  }
  if (session.data.targetKind !== "parquetFile") return items;

  const file = parquetRoutePage(route.file);
  if (!file) return items;
  // Overview is what the source crumb already points at, so it adds no level.
  if (file.page === "overview") return items;
  if (file.page === "schema" || file.page === "schema-field") {
    return [...items, ...schemaBreadcrumbItems(
      file,
      session.data.overview?.schema ?? [],
      parquetRoute,
      t,
    )];
  }
  return [
    ...items,
    ...parquetLevelBreadcrumbItems(
      file,
      session.data,
      parquetRoute,
      t,
    ),
  ];
}

/**
 * The crumb for one addressed Avro page. Exhaustive over the Route union so a
 * page added later cannot fall through to its own route identifier — which is
 * what an untranslated default label amounts to. Shared by a standalone Avro
 * Route and a Paimon data file's physical Avro Route, which name the same
 * levels.
 */
function icebergBreadcrumbItems(
  session: InspectionSessionBinding,
  route: Extract<InspectionRoute, { root: "file" }>,
  items: BreadcrumbItem[],
  t: Translate,
): BreadcrumbItem[] {
  if (session.data.targetKind !== "icebergTable" || route.file.kind !== "icebergTable") {
    return items;
  }
  const page = route.file.page;
  if (page.page === "overview") return items;
  const boundRoute: InspectionRoute = {
    root: "file",
    file: icebergRoute({ page: "bound-snapshot" }),
  };
  items.push({
    key: "iceberg-bound-snapshot",
    label: icebergRouteTitle({ page: "bound-snapshot" }, t),
    tone: "manifest",
    route: page.page === "bound-snapshot" ? undefined : boundRoute,
  });
  if (page.page === "bound-snapshot") return items;
  const simple: Partial<Record<typeof page.page, { label: string; tone: BreadcrumbItem["tone"] }>> = {
    // One label source with the page heading, so a Route cannot read two ways
    // depending on which band names it.
    schema: { label: icebergRouteTitle({ page: "schema" }, t), tone: "schema" },
    "partition-specs": { label: icebergRouteTitle({ page: "partition-specs" }, t), tone: "schema" },
    "sort-orders": { label: icebergRouteTitle({ page: "sort-orders" }, t), tone: "schema" },
    "manifest-occurrences": { label: icebergRouteTitle({ page: "manifest-occurrences" }, t), tone: "manifest" },
    "manifest-artifacts": { label: icebergRouteTitle({ page: "manifest-artifacts" }, t), tone: "manifest" },
    "file-identities": { label: icebergRouteTitle({ page: "file-identities" }, t), tone: "data-file" },
  };
  const direct = simple[page.page];
  if (direct) return [...items, { key: `iceberg-${page.page}`, ...direct }];
  if (page.page === "manifest-occurrence") {
    return [...items, {
      key: "iceberg-manifest-occurrences",
      label: icebergRouteTitle({ page: "manifest-occurrences" }, t),
      tone: "manifest",
      route: { root: "file", file: icebergRoute({ page: "manifest-occurrences" }) },
    }, {
      key: page.occurrenceRef,
      label: page.occurrenceRef,
      tone: "manifest",
    }];
  }
  if (page.page === "manifest" || page.page === "manifest-entry") {
    items.push({
      key: "iceberg-manifest-artifacts",
      label: icebergRouteTitle({ page: "manifest-artifacts" }, t),
      tone: "manifest",
      route: { root: "file", file: icebergRoute({ page: "manifest-artifacts" }) },
    }, {
      key: page.manifestRef,
      label: page.manifestRef,
      tone: "manifest",
      route: page.page === "manifest-entry"
        ? { root: "file", file: icebergRoute({ page: "manifest", manifestRef: page.manifestRef }) }
        : undefined,
    });
    if (page.page === "manifest-entry") {
      items.push({ key: page.entryRef, label: page.entryRef, tone: "data-file" });
    }
    return items;
  }
  if (page.page === "retained-value") {
    return [...items, {
      key: page.valueRef,
      label: icebergRouteTitle(page, t),
      tone: "page",
    }];
  }
  if (page.page !== "file-identity") return items;
  const memberRoute: InspectionRoute = {
    root: "file",
    file: icebergRoute({ ...page, within: null, physical: null }),
  };
  items.push({
    key: "iceberg-file-identities",
    label: icebergRouteTitle({ page: "file-identities" }, t),
    tone: "data-file",
    route: { root: "file", file: icebergRoute({ page: "file-identities" }) },
  }, {
    key: page.identityRef,
    label: page.fileName ?? page.identityRef,
    tone: "data-file",
    route: page.within || page.physical ? memberRoute : undefined,
  });
  if (page.physical?.kind === "orcFile") {
    const physical = page.physical.page;
    if (physical.page === "overview") return items;
    return [...items, {
      key: `iceberg-orc-${physical.page}`,
      // ORC's own nouns, from the keys the ORC views already use.
      label: physical.page === "schema"
        ? t("nav.schema")
        : "stripe" in physical
          ? t("orc.stripeLabel", { stripe: physical.stripe })
          : t("orc.stripes"),
      tone: "row-group",
    }];
  }
  if (page.physical?.kind === "avroFile") {
    const physical = page.physical.page;
    if (physical.page === "overview") return items;
    if (physical.page === "block-stored-payload") {
      return [...items, avroBreadcrumbItem({ page: "block", block: physical.block }, t), {
        key: `iceberg-avro-stored-${physical.block}`,
        label: t("pages.byteViewerStoredLayer"),
        tone: "page",
      }];
    }
    return [...items, avroBreadcrumbItem(physical, t)];
  }
  const within = addressedParquetPage(route);
  if (!within || !session.data.nested) return items;
  return [...items, ...parquetLevelBreadcrumbItems(
    within,
    session.data.nested,
    (nestedPage) => icebergRoute({ ...page, within: nestedPage, physical: null }),
    t,
  )];
}

function avroBreadcrumbItem(
  page: Exclude<AvroFileRoute, { page: "overview" | "block-stored-payload" }>,
  t: Translate,
): BreadcrumbItem {
  switch (page.page) {
    case "header":
      return { key: "avro-header", label: t("avro.header"), tone: "row-group" };
    case "schema":
      return { key: "avro-schema", label: t("nav.schema"), tone: "schema" };
    case "blocks":
      return { key: "avro-blocks", label: t("avro.dataBlocks"), tone: "row-group" };
    case "block":
      return {
        key: `avro-block-${page.block}`,
        label: t("avro.blockLabel", { block: page.block }),
        tone: "row-group",
      };
  }
}

/**
 * The Schema and Schema-field trail. Shared by a standalone Parquet Route and
 * a Paimon table's own Schema Route, which carries no field drill-in.
 */
function schemaBreadcrumbItems(
  file: Extract<ParquetFileRoute, { page: "schema" | "schema-field" }>,
  schema: SchemaField[],
  buildRoute: (page: ParquetFileRoute) => FileRoute,
  t: Translate,
): BreadcrumbItem[] {
  const items: BreadcrumbItem[] = [{
    key: "schema",
    label: t("nav.schema"),
    tone: "schema",
    route: { root: "file", file: buildRoute({ page: "schema" }) },
  }];
  if (file.page !== "schema-field") return items;
  const trace = findSchemaTrace(schema, file.fieldId) ?? [];
  trace.forEach((field) => items.push({
    key: `field:${field.id}`,
    label: field.name,
    tone: "schema",
    route: {
      root: "file",
      file: buildRoute({ page: "schema-field", fieldId: field.id }),
    },
  }));
  return items;
}

/**
 * The Row Groups / Row Group / Column Chunk / Page trail. Shared by a
 * standalone Parquet Route and a Paimon data file's nested Parquet levels —
 * `buildRoute` is what tells the two apart, since a nested Route must keep
 * naming the manifest and entry it drilled in from.
 */
function parquetLevelBreadcrumbItems(
  file: ParquetFileRoute,
  levels: ParquetLevels,
  buildRoute: (page: ParquetFileRoute) => FileRoute,
  t: Translate,
): BreadcrumbItem[] {
  if (
    file.page !== "row-groups"
    && file.page !== "row-group"
    && file.page !== "column-chunk"
    && file.page !== "page"
    && file.page !== "page-stored-payload"
  ) {
    return [];
  }
  const items: BreadcrumbItem[] = [{
    key: "row-groups",
    label: t("nav.rowGroups"),
    tone: "row-group",
    route: { root: "file", file: buildRoute({ page: "row-groups" }) },
  }];
  if (file.page === "row-groups") return items;

  items.push({
    key: `rg:${file.rowGroup}`,
    label: t("inspector.rowGroup", { rowGroup: file.rowGroup }),
    tone: "row-group",
    route: {
      root: "file",
      file: buildRoute({ page: "row-group", rowGroup: file.rowGroup }),
    },
  });
  if (file.page === "row-group") return items;

  const columnPath = parquetColumnPath(
    levels,
    file.rowGroup,
    file.column,
  );
  items.push({
    key: `column:${file.column}`,
    label: columnPath ?? t("pages.columnOrdinal", { column: file.column }),
    tone: "column-chunk",
    route: {
      root: "file",
      file: buildRoute({
        page: "column-chunk",
        rowGroup: file.rowGroup,
        column: file.column,
      }),
    },
  });
  if (file.page === "column-chunk") return items;

  const parquetPage = levels.pages[
    parquetPageCollectionKey(file.rowGroup, file.column)
  ]?.items.find((item) => item.ordinal === file.parquetPage);
  items.push({
    key: `page:${file.parquetPage}`,
    tone: "page",
    label: parquetPage
      ? t("pages.pageBreadcrumb", {
          ordinal: file.parquetPage,
          kind: parquetPageKindLabel(parquetPage.kind, t),
        })
      : t("workspace.outlinePage", { ordinal: file.parquetPage }),
    route: file.page === "page-stored-payload"
      ? {
          root: "file",
          file: buildRoute({
            page: "page",
            rowGroup: file.rowGroup,
            column: file.column,
            parquetPage: file.parquetPage,
          }),
        }
      : undefined,
  });
  if (file.page === "page-stored-payload") {
    items.push({
      key: "stored-payload",
      label: t("pages.byteViewerStoredLayer"),
      tone: "page",
    });
  }
  return items;
}

/**
 * The Paimon-native trail: Overview, Snapshot, Schema, Manifests, one
 * Manifest, one Data file, and — once the Route has drilled in — that file's
 * own nested Parquet trail, reusing the same helper a standalone file uses.
 */
function paimonBreadcrumbItems(
  session: InspectionSessionBinding,
  route: Extract<InspectionRoute, { root: "file" }>,
  items: BreadcrumbItem[],
  t: Translate,
): BreadcrumbItem[] {
  if (session.data.targetKind !== "paimonTable" || route.file.kind !== "paimonTable") {
    return items;
  }
  const page = route.file.page;
  const data = session.data;

  if (page.page === "overview") return items;
  if (page.page === "capabilities") {
    items.push({
      key: "capabilities",
      label: t("paimon.readerSupportTitle"),
      tone: "file",
    });
    return items;
  }
  if (page.page === "schema" && data.overview?.snapshotId === undefined) {
    items.push({ key: "schema", label: t("paimon.boundSchemaTitle"), tone: "schema" });
    return items;
  }
  const currentRoute: InspectionRoute = {
    root: "file",
    file: paimonRoute({ page: "current-revision" }),
  };
  if (page.page === "current-revision") {
    items.push({
      key: "current-revision",
      label: t("paimon.boundRevisionTitle"),
      tone: "manifest",
    });
    return items;
  }
  items.push({
    key: "current-revision",
    label: t("paimon.boundRevisionTitle"),
    tone: "manifest",
    route: currentRoute,
  });

  if (page.page === "snapshot") {
    items.push({ key: "snapshot", label: t("paimon.snapshotMetadataTitle"), tone: "file" });
    return items;
  }
  if (page.page === "schema") {
    items.push({ key: "schema", label: t("paimon.boundSchemaTitle"), tone: "schema" });
    return items;
  }

  if (page.page === "data-files") {
    items.push({ key: "data-files", label: t("paimon.dataFileMembershipTitle"), tone: "data-file" });
    return items;
  }

  if (page.page === "layout") {
    const layoutRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({ page: "layout" }),
    };
    items.push({
      key: "layout",
      label: t("paimon.physicalLayoutTitle"),
      tone: "data-file",
      route: page.partitionReference || page.bucketReference ? layoutRoute : undefined,
    });
    if (!page.partitionReference) return items;

    const accountPages = [
      data.sessionProjection?.currentRevisionPage,
      ...Object.values(data.sessionProjection?.outlineAccountPages ?? {}),
    ];
    const partitionPage = accountPages.find((candidate) => (
      candidate?.kind === "partitions"
      && candidate.items.some((item) => (
        item.partitionReference === page.partitionReference
      ))
    ));
    const partition = partitionPage?.kind === "partitions"
      ? partitionPage.items.find((item) => (
          item.partitionReference === page.partitionReference
        ))
      : undefined;
    const partitionLabel = page.partitionLabel ?? (partition
      ? partition.typedValues.status === "available"
        ? formatPaimonPartitionValues(partition.typedValues.values)
          || t("paimon.unpartitioned")
        : partition.rawBinaryRowHex
      : t("paimon.partitionIdentity"));
    const partitionRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "layout",
        partitionReference: page.partitionReference,
        partitionLabel,
        accountRequest: page.accountRequest,
      }),
    };
    items.push({
      key: `partition:${page.partitionReference}`,
      label: partitionLabel,
      tone: "data-file",
      route: page.bucketReference ? partitionRoute : undefined,
    });
    if (!page.bucketReference) return items;

    const bucketPage = accountPages.find((candidate) => (
      candidate?.kind === "bucketCoordinates"
      && candidate.items.some((item) => (
        item.bucketCoordinateReference === page.bucketReference
      ))
    ));
    const bucket = bucketPage?.kind === "bucketCoordinates"
      ? bucketPage.items.find((item) => (
          item.bucketCoordinateReference === page.bucketReference
        ))
      : undefined;
    const bucketMode = bucket?.mode ?? page.bucketMode;
    const bucketId = bucket?.bucketId ?? page.bucketId;
    items.push({
      key: `bucket:${page.bucketReference}`,
      label: bucketMode !== undefined && bucketId !== undefined
        ? t("paimon.bucketCoordinate", { mode: bucketMode, bucket: bucketId })
        : t("paimon.page.bucketCoordinates"),
      tone: "data-file",
    });
    return items;
  }
  if (page.page === "changelog") {
    const changelogRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({ page: "changelog" }),
    };
    items.push({
      key: "changelog",
      label: t("paimon.changelogArtifactsTitle"),
      tone: "manifest",
      route: page.manifestEntryReference ? changelogRoute : undefined,
    });
    if (!page.manifestEntryReference) return items;
    const accountPages = [
      data.sessionProjection?.currentRevisionPage,
      ...Object.values(data.sessionProjection?.outlineAccountPages ?? {}),
    ];
    const selectedPage = accountPages.find((candidate) => (
      candidate?.kind === "changelogEntries"
      && candidate.items.some((item) => (
        item.manifestEntryReference === page.manifestEntryReference
      ))
    ));
    const entry = selectedPage?.kind === "changelogEntries"
      ? selectedPage.items.find((item) => (
          item.manifestEntryReference === page.manifestEntryReference
        ))
      : undefined;
    items.push({
      key: `changelog:${page.manifestEntryReference}`,
      label: entry?.fileName ?? t("paimon.changelogOccurrenceTitle"),
      tone: "manifest",
    });
    return items;
  }
  if (page.page === "index" || page.page === "deletion-vector") {
    const indexEntryReference = page.indexEntryReference;
    const indexesRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({ page: "index" }),
    };
    items.push({
      key: "indexes",
      label: t("paimon.tableIndexesTitle"),
      tone: "manifest",
      route: indexEntryReference ? indexesRoute : undefined,
    });
    if (!indexEntryReference) return items;

    const accountPages = [
      data.sessionProjection?.currentRevisionPage,
      ...Object.values(data.sessionProjection?.outlineAccountPages ?? {}),
    ];
    const indexPage = accountPages.find((candidate) => (
      candidate?.kind === "indexEntries"
      && candidate.items.some((item) => item.indexEntryReference === indexEntryReference)
    ));
    const indexEntry = indexPage?.kind === "indexEntries"
      ? indexPage.items.find((item) => item.indexEntryReference === indexEntryReference)
      : undefined;
    const indexLabel = page.indexLabel
      ?? indexEntry?.indexType
      ?? t("paimon.indexEntryScope");
    items.push({
      key: `index:${indexEntryReference}`,
      label: indexLabel,
      tone: "manifest",
      route: page.page === "deletion-vector"
        ? {
            root: "file",
            file: paimonRoute({
              page: "index",
              indexEntryReference,
              indexLabel,
              accountRequest: page.accountRequest,
            }),
          }
        : undefined,
    });
    if (page.page === "deletion-vector") {
      const declarationPage = accountPages.find((candidate) => (
        candidate?.kind === "deletionVectors"
        && candidate.items.some((item) => (
          item.declarationReference === page.declarationReference
        ))
      ));
      const declaration = declarationPage?.kind === "deletionVectors"
        ? declarationPage.items.find((item) => (
            item.declarationReference === page.declarationReference
          ))
        : undefined;
      items.push({
        key: `deletion-vector:${page.declarationReference}`,
        label: declaration?.declaredFileName ?? t("paimon.deletionVectorsTitle"),
        tone: "manifest",
      });
    }
    return items;
  }

  const manifestsRoute: InspectionRoute = {
    root: "file",
    file: paimonRoute({ page: "manifests" }),
  };
  if (page.page !== "data-file") {
    items.push({
      key: "manifests",
      label: t("paimon.manifestOccurrencesTitle"),
      tone: "manifest",
      route: manifestsRoute,
    });
  }
  if (page.page === "manifests") return items;

  const manifestAccountPages = [
    data.sessionProjection?.currentRevisionPage,
    ...Object.values(data.sessionProjection?.outlineAccountPages ?? {}),
  ];
  const occurrencePage = manifestAccountPages.find((candidate) => (
    candidate?.kind === "manifestOccurrences" && candidate.parent === null
  ));

  if (page.page === "manifest") {
    const occurrence = occurrencePage?.kind === "manifestOccurrences"
      ? occurrencePage.items.find((item) => (
          item.manifestOccurrenceReference === page.manifestOccurrenceReference
        ))
      : undefined;
    if (occurrence) {
      items.push({
        key: `manifest-list:${occurrence.role}:${occurrence.declaringManifestList}`,
        label: t(`paimon.manifestList.${occurrence.role}` as const),
        tone: "manifest",
      });
    }
    items.push({
      key: `manifest:${page.manifestOccurrenceReference}`,
      label: occurrence
        ? t("paimon.manifestOccurrenceLabel", {
            ordinal: occurrence.sourceOrdinal,
            manifest: occurrence.manifestFileName,
          })
        : page.manifest,
      tone: "manifest",
    });
    return items;
  }
  if (page.page === "manifest-entry") {
    const entryPage = manifestAccountPages.find((candidate) => (
      candidate?.kind === "manifestEntries"
      && candidate.items.some((item) => (
        item.manifestEntryReference === page.manifestEntryReference
      ))
    ));
    const entry = entryPage?.kind === "manifestEntries"
      ? entryPage.items.find((item) => (
          item.manifestEntryReference === page.manifestEntryReference
        ))
      : undefined;
    const occurrence = entry && occurrencePage?.kind === "manifestOccurrences"
      ? occurrencePage.items.find((item) => (
          item.manifestArtifactReference === entry.manifestArtifactReference
        ))
      : undefined;
    if (occurrence) {
      items.push({
        key: `manifest-list:${occurrence.role}:${occurrence.declaringManifestList}`,
        label: t(`paimon.manifestList.${occurrence.role}` as const),
        tone: "manifest",
      }, {
        key: `manifest:${occurrence.manifestOccurrenceReference}`,
        label: t("paimon.manifestOccurrenceLabel", {
          ordinal: occurrence.sourceOrdinal,
          manifest: occurrence.manifestFileName,
        }),
        tone: "manifest",
        route: {
          root: "file",
          file: paimonRoute({
            page: "manifest",
            manifest: occurrence.manifestFileName,
            manifestOccurrenceReference: occurrence.manifestOccurrenceReference,
            accountRequest: entryPage?.kind === "manifestEntries"
              ? {
                  kind: entryPage.kind,
                  parent: entryPage.parent,
                  offset: entryPage.offset,
                  limit: entryPage.limit,
                }
              : undefined,
          }),
        },
      }, {
        key: `manifest-artifact:${occurrence.manifestArtifactReference}`,
        label: t("paimon.sharedManifestArtifactLabel", {
          manifest: occurrence.manifestFileName,
        }),
        tone: "manifest",
      });
    }
    items.push({
      key: `manifest-entry:${page.manifestEntryReference}`,
      label: entry
        ? `${entry.changeKind} · ${entry.fileName}`
        : t("paimon.entriesTitle"),
      tone: "manifest",
    });
    return items;
  }

  if (
    page.page === "data-file"
    && !page.dataFileIdentityReference
    && typeof page.manifest === "string"
    && typeof page.entry === "number"
  ) {
    const legacyManifest = page.manifest;
    const legacyEntryOrdinal = page.entry;
    items.push({
      key: "manifests",
      label: t("paimon.manifestOccurrencesTitle"),
      tone: "manifest",
      route: manifestsRoute,
    });
    const manifestLabel = data.manifests?.items.find(
      (item) => item.reference === legacyManifest,
    )?.fileName ?? legacyManifest;
    items.push({
      key: `manifest:${legacyManifest}`,
      label: manifestLabel,
      tone: "manifest",
    });
    const entry = data.manifestEntries[legacyManifest]?.items.find(
      (item) => item.ordinal === legacyEntryOrdinal,
    );
    const dataFileRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({ ...page, within: null }),
    };
    items.push({
      key: `data-file:${legacyManifest}:${legacyEntryOrdinal}`,
      label: entry?.fileName ?? t("paimon.dataFileTitle"),
      tone: "data-file",
      route: dataFileRoute,
    });
    const within = addressedParquetPage(route);
    if (!within || !data.nested) return items;
    return [
      ...items,
      ...parquetLevelBreadcrumbItems(
        within,
        data.nested,
        (nestedPage) => paimonRoute({ ...page, within: nestedPage }),
        t,
      ),
    ];
  }

  const revealPath = page.revealPath ?? { kind: "dataFileMembership" as const };
  switch (revealPath.kind) {
    case "dataFileMembership":
      items.push({
        key: "data-files",
        label: t("paimon.dataFileMembershipTitle"),
        tone: "data-file",
        route: { root: "file", file: paimonRoute({ page: "data-files" }) },
      });
      break;
    case "bucketCoordinate": {
      const bucketRequest = {
        kind: "bucketCoordinates" as const,
        parent: {
          kind: "partition" as const,
          partitionReference: revealPath.partitionReference,
        },
        offset: 0,
        limit: paimonAccountPageLimit(),
      };
      items.push({
        key: "layout",
        label: t("paimon.physicalLayoutTitle"),
        tone: "data-file",
        route: { root: "file", file: paimonRoute({ page: "layout" }) },
      }, {
        key: `partition:${revealPath.partitionReference}`,
        label: revealPath.partitionLabel || t("paimon.partitionIdentity"),
        tone: "data-file",
        route: {
          root: "file",
          file: paimonRoute({
            page: "layout",
            partitionReference: revealPath.partitionReference,
            partitionLabel: revealPath.partitionLabel,
            accountRequest: bucketRequest,
          }),
        },
      }, {
        key: `bucket:${revealPath.bucketCoordinateReference}`,
        label: t("paimon.bucketCoordinate", {
          mode: revealPath.bucketMode,
          bucket: revealPath.bucketId,
        }),
        tone: "data-file",
        route: {
          root: "file",
          file: paimonRoute({
            page: "layout",
            partitionReference: revealPath.partitionReference,
            partitionLabel: revealPath.partitionLabel,
            bucketReference: revealPath.bucketCoordinateReference,
            bucketMode: revealPath.bucketMode,
            bucketId: revealPath.bucketId,
            accountRequest: page.accountRequest,
          }),
        },
      });
      break;
    }
    case "manifestEntry": {
      const entryRequest = {
        kind: "manifestEntries" as const,
        parent: {
          kind: "manifestArtifact" as const,
          manifestArtifactReference: revealPath.manifestArtifactReference,
        },
        offset: 0,
        limit: paimonAccountPageLimit(),
      };
      items.push({
        key: "manifests",
        label: t("paimon.manifestOccurrencesTitle"),
        tone: "manifest",
        route: manifestsRoute,
      }, {
        key: `manifest-list:${revealPath.manifestRole}:${revealPath.declaringManifestList}`,
        label: t(`paimon.manifestList.${revealPath.manifestRole}` as const),
        tone: "manifest",
      }, {
        key: `manifest:${revealPath.manifestOccurrenceReference}`,
        label: t("paimon.manifestOccurrenceLabel", {
          ordinal: revealPath.sourceOrdinal,
          manifest: revealPath.manifestFileName,
        }),
        tone: "manifest",
        route: {
          root: "file",
          file: paimonRoute({
            page: "manifest",
            manifest: revealPath.manifestFileName,
            manifestOccurrenceReference: revealPath.manifestOccurrenceReference,
            manifestRole: revealPath.manifestRole,
            declaringManifestList: revealPath.declaringManifestList,
            sourceOrdinal: revealPath.sourceOrdinal,
            manifestArtifactReference: revealPath.manifestArtifactReference,
            accountRequest: entryRequest,
          }),
        },
      }, {
        key: `manifest-artifact:${revealPath.manifestArtifactReference}`,
        label: t("paimon.sharedManifestArtifactLabel", {
          manifest: revealPath.manifestFileName,
        }),
        tone: "manifest",
      }, {
        key: `manifest-entry:${revealPath.manifestEntryReference}`,
        label: `${t(`paimon.changeKind.${revealPath.changeKind}` as const)} · ${revealPath.entryFileName}`,
        tone: "manifest",
        route: {
          root: "file",
          file: paimonRoute({
            page: "manifest-entry",
            manifestEntryReference: revealPath.manifestEntryReference,
            dataFileRevealPath: revealPath,
            accountRequest: entryRequest,
          }),
        },
      });
      break;
    }
    case "deletionVector": {
      const declarationsRequest = {
        kind: "deletionVectors" as const,
        parent: {
          kind: "indexEntry" as const,
          indexEntryReference: revealPath.indexEntryReference,
        },
        offset: 0,
        limit: paimonAccountPageLimit(),
      };
      items.push({
        key: "indexes",
        label: t("paimon.tableIndexesTitle"),
        tone: "manifest",
        route: { root: "file", file: paimonRoute({ page: "index" }) },
      }, {
        key: `index:${revealPath.indexEntryReference}`,
        label: revealPath.indexLabel || t("paimon.indexEntryScope"),
        tone: "manifest",
        route: {
          root: "file",
          file: paimonRoute({
            page: "index",
            indexEntryReference: revealPath.indexEntryReference,
            indexLabel: revealPath.indexLabel,
            accountRequest: declarationsRequest,
          }),
        },
      }, {
        key: `deletion-vector:${revealPath.declarationReference}`,
        label: revealPath.declaredFileName,
        tone: "manifest",
        route: {
          root: "file",
          file: paimonRoute({
            page: "deletion-vector",
            declarationReference: revealPath.declarationReference,
            indexEntryReference: revealPath.indexEntryReference,
            indexLabel: revealPath.indexLabel,
            declaredFileName: revealPath.declaredFileName,
            accountRequest: declarationsRequest,
          }),
        },
      });
      break;
    }
  }

  const identityPage = data.sessionProjection?.currentRevisionPage;
  const identity = identityPage?.kind === "dataFileIdentities"
    ? identityPage.items.find((item) => (
        item.dataFileIdentityReference === page.dataFileIdentityReference
      ))
    : undefined;
  const entryLabel = page.dataFileName ?? identity?.fileName;
  const dataFileRoute: InspectionRoute = identity
    ? routeForPaimonDataFileIdentity(identity, page.accountRequest, revealPath)
    : {
        root: "file",
        file: paimonRoute({ ...page, within: null, physical: page.physical ?? null }),
      };
  items.push({
    key: `data-file:${page.dataFileIdentityReference}`,
    label: entryLabel ?? t("paimon.dataFileTitle"),
    tone: "data-file",
    route: dataFileRoute,
  });

  if (page.physical?.kind === "orcFile") {
    const physicalPage = page.physical.page;
    const physicalRoute = (
      next: Extract<typeof page.physical, { kind: "orcFile" }>["page"],
    ): InspectionRoute => ({
      root: "file",
      file: paimonRoute({
        ...page,
        within: null,
        physical: { kind: "orcFile", page: next },
      }),
    });
    // The data-file crumb above is the file; the Overview Route is that page,
    // so it adds no level of its own.
    if (physicalPage.page === "overview") return items;
    if (physicalPage.page === "schema") {
      return [...items, { key: "orc-schema", label: t("nav.schema"), tone: "schema" }];
    }
    const stripe = physicalPage.page === "stripe"
      || physicalPage.page === "column"
      || physicalPage.page === "stream"
      || physicalPage.page === "stream-stored-payload"
      ? physicalPage.stripe
      : null;
    const nested = data.nestedOrc;
    const stream = physicalPage.page === "stream"
      || physicalPage.page === "stream-stored-payload"
      ? Object.values(nested?.streams ?? {})
        .flatMap((window) => window.items)
        .find((item) => (
          item.stripeOrdinal === physicalPage.stripe
          && item.streamOrdinal === physicalPage.stream
        ))
      : undefined;
    const column = physicalPage.page === "column" ? physicalPage.column : stream?.columnId;
    return [
      ...items,
      {
        key: "orc-stripes",
        label: t("orc.stripes"),
        tone: "row-group",
        route: physicalRoute({ page: "stripes" }),
      },
      ...(stripe === null ? [] : [{
        key: `orc-stripe-${stripe}`,
        label: t("orc.stripeLabel", { stripe }),
        tone: "row-group" as const,
        route: physicalRoute({ page: "stripe", stripe }),
      }]),
      ...(column === undefined ? [] : [{
        key: `orc-column-${column}`,
        label: t("orc.columnLabel", { column }),
        tone: "column-chunk" as const,
        route: physicalRoute({ page: "column", stripe: stripe ?? 0, column }),
      }]),
      ...(physicalPage.page === "stream" || physicalPage.page === "stream-stored-payload" ? [{
        key: `orc-stream-${physicalPage.stream}`,
        label: t("orc.streamLabel", { stream: physicalPage.stream }),
        tone: "page" as const,
        route: physicalPage.page === "stream-stored-payload"
          ? physicalRoute({
              page: "stream",
              stripe: physicalPage.stripe,
              stream: physicalPage.stream,
            })
          : undefined,
      }] : []),
      ...(physicalPage.page === "stream-stored-payload" ? [{
        key: `orc-stream-stored-${physicalPage.stream}`,
        label: t("pages.byteViewerStoredLayer"),
        tone: "page" as const,
      }] : []),
    ];
  }
  if (page.physical?.kind === "avroFile") {
    const physicalPage = page.physical.page;
    const physicalRoute = (
      next: Extract<typeof page.physical, { kind: "avroFile" }>["page"],
    ): InspectionRoute => ({
      root: "file",
      file: paimonRoute({
        ...page,
        within: null,
        physical: { kind: "avroFile", page: next },
      }),
    });
    // The data-file crumb above is the file; the Overview Route is that page.
    if (physicalPage.page === "overview") return items;
    if (physicalPage.page === "block-stored-payload") {
      return [...items, {
        ...avroBreadcrumbItem({ page: "block", block: physicalPage.block }, t),
        route: physicalRoute({ page: "block", block: physicalPage.block }),
      }, {
        key: `avro-block-stored-${physicalPage.block}`,
        label: t("pages.byteViewerStoredLayer"),
        tone: "page" as const,
      }];
    }
    return [...items, avroBreadcrumbItem(physicalPage, t)];
  }

  const within = addressedParquetPage(route);
  if (!within || !data.nested) return items;
  return [
    ...items,
    ...parquetLevelBreadcrumbItems(
      within,
      data.nested,
      (nestedPage) => paimonRoute({ ...page, within: nestedPage }),
      t,
    ),
  ];
}

export function inspectionTabId(tabId: string): string {
  return `inspection-tab-${tabId}`;
}

export function inspectionPanelId(tabId: string): string {
  return `inspection-panel-${tabId}`;
}

/** The Tab a Pane currently selects, as the strip draws it. */
function selectedWorkbenchTabElement(paneId: PaneId): Element | null {
  return document.querySelector(
    `[data-workspace-tab-pane="${paneId}"] > [role="tab"][aria-selected="true"]`,
  );
}
