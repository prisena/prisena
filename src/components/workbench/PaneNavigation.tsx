import { Tag } from "../primitives/Tag";
import { capturedCopyAccessKey } from "../../workbench/sourceAccessPresentation";
import { measureUiAction } from "../../performance/uiActionPerformance";
import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FocusEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from "react";
import {
  documentFunctionIsRequestable,
  isRequestableCallability,
  useFormatCapabilities,
  type FormatCapabilities,
} from "../../formats/frontend";
import { useI18n, type MessageKey } from "../../i18n";
import { cx } from "../../shared/classNames";
import { copyTextToClipboard } from "../../shared/clipboard";
import { NO_TEXT_SELECTION_ATTRIBUTE } from "../../shared/textSelection";
import type {
  DocumentPageDescriptor,
  GenerationTabBinding,
  InspectionRoute,
  InspectionSessionBinding,
  OpeningTabBinding,
  PaneId,
  RunView,
  WorkspaceTabBinding,
} from "../../types";
import {
  documentPageIdOfRoute,
  landingPageId,
  resolveDocumentPage,
} from "../../formats/frontend/documentModel";
import {
  documentFileRoute,
  inspectionRouteKey,
  overviewFileRoute,
} from "../../workbench/inspectionRoute";
import { generationPhaseLabelKey } from "../generator/generationPresentation";
import { useContextMenu } from "../overlays/ContextMenu";
import { ConfirmDialog } from "../overlays/ConfirmDialog";
import { RunStateLight, runStateLabel } from "../run/RunStatus";
import { runStateIsPending } from "../../workbench/runRecords";
import { RUN_PART_LABELS, RUN_VIEW_ICONS, RUN_VIEW_LABELS, runOrdinalName } from "../../workbench/runDisplayName";
import { canBulkCloseTab } from "../../workbench/runTabActions";
import {
  DropdownMenu,
  DropdownMenuItem,
  DropdownMenuSeparator,
} from "../overlays/DropdownMenu";
import {
  elementContextMenuAnchor,
  isContextMenuKey,
  pointerContextMenuAnchor,
  type ContextMenuAnchor,
} from "../overlays/contextMenuModel";
import { Spinner } from "../primitives/Spinner";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { boundIcon, crumbVisual, type DocumentCrumbTone } from "../document/documentIcons";
import { StructuralQuickNavigation } from "./StructuralQuickNavigation";
import { documentBreadcrumbPages, matchBreadcrumbPage } from "./documentBreadcrumbPages";
import { projectInspectionOutlineReveal } from "./inspectionOutlineModel";
import { useInspectionPathListing } from "./useInspectionPathListing";
import {
  useWorkbenchActions,
  useWorkbenchPane,
} from "./WorkbenchProjectionContext";
import {
  DraggableWorkspaceGroup,
  SortableWorkspaceTab,
} from "./WorkspaceTabDnd";
import { tabStripWheelDelta } from "./tabStripWheel";
import {
  routeBarContextMenuEntries,
  tabBarContextMenuEntries,
  tabContextMenuEntries,
} from "./workbenchContextMenus";
import {
  workbenchTabContexts,
  workbenchTabSourcePath,
  workbenchTabTitle,
} from "./workbenchTabPresentation";

export const PaneNavigation = memo(function PaneNavigation({
  onNavigate,
}: {
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  const {
    pane,
    paneIndex,
    otherPaneId,
  } = useWorkbenchPane();
  const workspaceActions = useWorkbenchActions();
  const tabContexts = useMemo(() => workbenchTabContexts(pane.tabs, t), [pane.tabs, t]);
  const session = pane.activeSession;
  const fileCopyAccess = session?.tab.kind === "file" ? capturedCopyAccessKey(session.document.overview.sourceAccess) : null;
  const generation = pane.activeGeneration;
  // The strip's own actions act on whichever Tab is active, Session-bound or
  // not; only the Session-specific ones below ask which kind it is.
  const activeTab = pane.tabs.find((tab) => tab.tabId === pane.activeTabId) ?? null;
  const tabStripRef = useTabStripWheelScrolling();
  const holdFocusedTab = useTabReplacementFocus(pane.tabs, pane.activeTabId);
  const showContextMenu = useContextMenu();
  // A batch close skips pending and pinned Runs; a single Close still asks
  // before canceling a pending Run and can close a pinned one.
  const canCloseTab = canBulkCloseTab;
  const [confirmingClose, setConfirmingClose] = useState<WorkspaceTabBinding | null>(null);
  const closeOne = (candidate: WorkspaceTabBinding) => {
    if (workbenchTabCloseDisabled(candidate)) return;
    if (workbenchTabRunPending(candidate)) setConfirmingClose(candidate);
    else void workspaceActions.closeTab(candidate.tabId);
  };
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
        closeOne: { enabled: (candidate) => !workbenchTabCloseDisabled(candidate), close: closeOne },
        actions: workspaceActions,
        copyText: copyTextToClipboard,
        number: formats.number,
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
              context={tabContexts.get(tab.tabId)}
              tabs={pane.tabs}
              index={index}
              active={tab.tabId === pane.activeTabId}
              closeDisabled={workbenchTabCloseDisabled(tab)}
              paneId={pane.id}
              onActivate={() => workspaceActions.activateTab(pane.id, tab.tabId)}
              onMove={(targetIndex) => (
                workspaceActions.moveTab(tab.tabId, pane.id, targetIndex)
              )}
              onActivateTab={(tabId) => workspaceActions.activateTab(pane.id, tabId)}
              onClose={() => closeOne(tab)}
              onUnpin={() => workspaceActions.setRunTabPinned(tab.tabId, false)}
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
            {fileCopyAccess && <Tag tone="neutral">{t(fileCopyAccess)}</Tag>}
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
                      <strong title={[title, tab.kind === "run" ? tab.runId : null, workbenchTabSourcePath(tab)].filter(Boolean).join("\n")}>
                        <span className="pane-tab-overflow__name">{title}</span>
                        {tabContexts.has(tab.tabId) && (
                          <span className="workbench-tab__context">{tabContexts.get(tab.tabId)}</span>
                        )}
                        {tab.kind === "file" && tab.duplicateOrdinal > 1 && (
                          <span className="workbench-tab__duplicate">#{tab.duplicateOrdinal}</span>
                        )}
                      </strong>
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
                    <strong>{t(fileCopyAccess ? "storageBrowser.copy.againOther" : "workspace.openLatestOther")}</strong>
                  </DropdownMenuItem>
                )}
              </DropdownMenu>
            )}
            {session?.tab.kind === "file" && (
              <>
                <button
                  type="button"
                  disabled={false}
                  aria-label={t(fileCopyAccess ? "storageBrowser.copy.again" : "workspace.openLatest")}
                  title={t(fileCopyAccess ? "storageBrowser.copy.againHelp" : "workspace.openLatestCurrentHelp")}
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
      <RunningRunCloseConfirm
        tab={confirmingClose}
        onConfirm={(tab) => {
          setConfirmingClose(null);
          void workspaceActions.closeRunningRunTab(tab.tabId);
        }}
        onCancel={() => setConfirmingClose(null)}
      />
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
                  <WorkbenchIcon name={tab.target.targetKind ? targetKindIcon(tab.target.targetKind) : "dataFile"} />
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
  context,
  tabs,
  index,
  active,
  closeDisabled,
  paneId,
  onActivate,
  onMove,
  onActivateTab,
  onClose,
  onUnpin,
  onContextMenu,
}: {
  tab: WorkspaceTabBinding;
  context?: string;
  tabs: readonly WorkspaceTabBinding[];
  index: number;
  active: boolean;
  closeDisabled: boolean;
  paneId: PaneId;
  onActivate(): void;
  onMove(targetIndex: number): void;
  onActivateTab(tabId: string): void;
  onClose(): void;
  onUnpin(): void;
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
  const pinned = tab.kind === "run" && tab.pinned;
  const visibleTitle = tab.kind === "run" && !active ? runOrdinalName(tab.displayOrdinal, t) : title;
  const fact = (label: MessageKey, value: string) => t("workspace.tabTooltipFact", {
    label: t(label),
    value,
  });
  const tooltip = tab.kind === "opening"
    ? [title, tab.target.sourcePath, t(tab.failure !== null ? "workspace.openFailed" : "workspace.openingTab"), tab.failure?.message].filter(Boolean).join("\n")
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
        // A Run Tab's hover text holds the Run's whole SQL and its state.
        tab.kind === "run" ? `${t(runStateLabel(tab.execution.state))} · ${tab.runId}` : null,
        tab.kind === "run" ? tab.execution.input.sql : null,
        pinned ? t("run.pinned") : null,
        tab.sourcePath,
        fact("workspace.targetRevision", tab.sourceRevision),
        ...(tab.fileSize === undefined ? [] : [fact("overview.fileSize", formats.bytes(tab.fileSize))]),
        ...(tab.modifiedAt === undefined ? [] : [fact("workspace.modifiedAt", formats.sourceDateTime(tab.modifiedAt))]),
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
              tab.kind === "run" && "is-run",
              pinned && "is-pinned",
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
                || workbenchTabRunPending(tab) ? true : undefined}
              aria-keyshortcuts="ArrowLeft ArrowRight Home End Alt+Shift+ArrowLeft Alt+Shift+ArrowRight"
              tabIndex={active ? 0 : -1}
              title={tooltip}
              onClick={(event) => measureUiAction("tab",event.nativeEvent,onActivate)}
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
                measureUiAction("tab",event.nativeEvent,() => onActivateTab(nextTab.tabId));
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
              <span className="workbench-tab__name">{visibleTitle}</span>
              {pinned && <span className="visually-hidden">{t("run.pinned")}</span>}
              {context && <span className="workbench-tab__context">{context}</span>}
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
              aria-label={pinned ? t("run.unpinNamedTab", { name: runOrdinalName(tab.displayOrdinal, t) })
                : tab.kind === "opening" && tab.failure === null
                ? t("workspace.cancelOpeningTab", { name: title })
                : t("workspace.closeTab", { name: title })}
              disabled={pinned ? tab.closing : closeDisabled}
              // A disabled Cancel on an Opening Tab is not a busy read — nothing
              // has been read yet. Reusing the Session copy told the reader to
              // wait for a read to finish while the same button announced itself
              // as "Cancel opening".
              title={pinned ? t("run.unpinTab") : !closeDisabled ? undefined
                : tab.kind === "opening" ? t("workspace.openCancelUnavailable")
                : t("workspace.closeBusy")}
              onClick={(event) => {
                event.stopPropagation();
                if (pinned) onUnpin();
                else onClose();
              }}
            >
              <WorkbenchIcon name={pinned ? "pin" : "close"} />
            </button>
          </div>
        );
      }}
    </SortableWorkspaceTab>
  );
}

/**
 * Whether the strip refuses to close a Tab right now: one already closing, a
 * Session's last Tab while its Query still settles, or an Open that cannot yet
 * be asked to stop. The ✕ and the context menu read this together, so the two
 * cannot disagree about the same Tab. A queued or running Run's Tab can close,
 * after the reader confirms that closing it cancels the Run.
 */
export function workbenchTabCloseDisabled(tab: WorkspaceTabBinding): boolean {
  return tab.closing
    || ((tab.kind === "file" || tab.kind === "run") && tab.closeHeld)
    || (tab.kind === "opening" && tab.failure === null && !tab.cancellable);
}

/** Whether a Tab holds a Run that is still queued or running. */
export function workbenchTabRunPending(tab: WorkspaceTabBinding): boolean {
  return tab.kind === "run" && runStateIsPending(tab.execution.state);
}

/** Closing a queued or running Run's Tab cancels the Run, so its Close asks first. */
function RunningRunCloseConfirm({ tab, onConfirm, onCancel }: {
  tab: WorkspaceTabBinding | null;
  onConfirm(tab: WorkspaceTabBinding): void;
  onCancel(): void;
}) {
  const { t } = useI18n();
  const run = tab?.kind === "run" ? tab : null;
  const name = run ? runOrdinalName(run.displayOrdinal, t) : "";
  const state = run ? t(runStateLabel(run.execution.state)).toLowerCase() : "";
  return (
    <ConfirmDialog
      open={run !== null}
      title={t("run.closeRunningTitle", { name })}
      body={t("run.closeRunningBody", { name, state })}
      confirmLabel={t("run.closeRunningConfirm")}
      cancelLabel={t("run.closeRunningKeep")}
      destructive
      onConfirm={() => { if (run) onConfirm(run); }}
      onCancel={onCancel}
    />
  );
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

export type Translate = ReturnType<typeof useI18n>["t"];

function TabGlyph({ tab }: { tab: WorkspaceTabBinding }) {
  if (tab.kind === "opening") return tab.failure !== null
    ? <WorkbenchIcon name={tab.target.targetKind ? targetKindIcon(tab.target.targetKind) : "dataFile"} />
    : tab.attempt?.snapshot?.status === "queued" ? <span className="opening-queued-icon" /> : <Spinner />;
  if (tab.kind === "generation") return <WorkbenchIcon name="generator" />;
  // A Run Tab shows its Run's state: waiting or running, failed or
  // canceled; a succeeded Run shows the Run mark.
  if (tab.kind === "run") {
    return tab.execution.state === "succeeded"
      ? <WorkbenchIcon name="run" />
      : <RunStateLight state={tab.execution.state} />;
  }
  return <WorkbenchIcon name={targetKindIcon(tab.targetKind)} />;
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

export interface BreadcrumbItem {
  key: string;
  label: string;
  tone:
    | "file"
    | "page"
    | "query"
    | "revision"
    | "run"
    | DocumentCrumbTone;
  /** The crumb's own icon: a document page's; otherwise its tone's. */
  icon?: WorkbenchIconName;
  route?: InspectionRoute;
  deferredPage?: DocumentPageDescriptor;
  /** Missing ancestry may be discovered; ambiguous ancestry must stay inert. */
  ancestorResolution?: "missing" | "ambiguous";
}

export function Breadcrumbs({
  session,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const currentCapabilities = useFormatCapabilities();
  const formatCapabilities = session.producer
    ? currentCapabilities.forProvider(session.producer) : currentCapabilities;
  const items = breadcrumbItems(session, t);
  const missingAncestor = items.some((item) => item.ancestorResolution === "missing")
    && !items.some((item) => item.ancestorResolution === "ambiguous");
  const reveal = useMemo(() => missingAncestor ? projectInspectionOutlineReveal(session) : null,
    [missingAncestor, session]);
  useInspectionPathListing(session, reveal?.listing ?? null, () => missingAncestor);
  const currentRouteAvailable = breadcrumbRouteAvailable(
    session.route,
    formatCapabilities,
  );
  return (
    <nav className="structural-breadcrumbs" aria-label={t("workspace.breadcrumbAria")}>
      <ol>
      {items.map((item, index) => {
          const current = index === items.length - 1;
          const route = item.route && breadcrumbRouteAvailable(
            item.route,
            formatCapabilities,
          )
            ? item.route
            : undefined;
          const deferredPage = item.deferredPage && breadcrumbDeferredAvailable(item.deferredPage, session, formatCapabilities)
            ? item.deferredPage : undefined;
          const content = (
            <>
              <span className="structural-breadcrumbs__item-icon">
                <WorkbenchIcon name={item.icon ?? breadcrumbIcon(item.tone, session)} />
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
              ) : !route && !deferredPage ? (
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
                  onClick={() => {
                    if (route) onNavigate(route);
                    else if (deferredPage) {
                      const view = session.document;
                      const from = session.route.root === "file"
                        ? documentPageIdOfRoute(session.route.file, view.overview, view.descriptors) : null;
                      session.actions.openDocumentLink(from ?? landingPageId(view.overview),
                        { kind: "deferredPage", page: deferredPage }, item.label);
                    }
                  }}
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
 * Editor cannot present. Revision, Run and Query retain their Workbench-owned
 * behavior.
 */
function breadcrumbRouteAvailable(
  route: InspectionRoute,
  formatCapabilities: FormatCapabilities,
): boolean {
  if (route.root !== "file") return true;
  return isRequestableCallability(formatCapabilities.projectRoute(route.file).required.callability);
}

function breadcrumbDeferredAvailable(
  descriptor: DocumentPageDescriptor,
  session: InspectionSessionBinding,
  capabilities: FormatCapabilities,
): boolean {
  return session.tab.presentation.state !== "lost" && !session.tab.closing
    && documentFunctionIsRequestable(capabilities, capabilities.frontendModule(session.tab.targetKind), descriptor.load.functionId);
}

function breadcrumbIcon(
  tone: BreadcrumbItem["tone"],
  session: InspectionSessionBinding,
): WorkbenchIconName {
  switch (tone) {
    case "file":
      return targetKindIcon(session.tab.targetKind);
    case "page":
    case "data":
    case "data-file":
    case "schema":
    case "level-1":
    case "level-2":
    case "level-3":
    case "level-4":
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

/**
 * The Tab's trail as the breadcrumb draws it, each crumb with its icon and —
 * only where this build can present it — its route. The Properties Tool
 * names where its subject sits with the same crumbs (ADR-0158), so the two
 * never disagree about a level's name, colour or way there.
 */
export function breadcrumbTrail(
  session: InspectionSessionBinding,
  t: Translate,
  formatCapabilities: FormatCapabilities,
): (BreadcrumbItem & { readonly icon: WorkbenchIconName })[] {
  return breadcrumbItems(session, t).map(({ route, deferredPage, ...item }) => ({
    ...item,
    icon: item.icon ?? breadcrumbIcon(item.tone, session),
    ...(route && breadcrumbRouteAvailable(route, formatCapabilities) ? { route } : {}),
    ...(deferredPage && breadcrumbDeferredAvailable(deferredPage, session, formatCapabilities) ? { deferredPage } : {}),
  }));
}

function breadcrumbItems(
  session: InspectionSessionBinding,
  t: Translate,
): BreadcrumbItem[] {
  const route = session.route;
  if (session.tab.kind === "run" && route.root === "run") {
    // `Run 3 › Plan › Physical executed`: the Run, its view, and the address
    // the page shows there (ADR-0182). The last crumb lists the Run's other
    // addresses; a Run with no evidence yet names only itself.
    const items: BreadcrumbItem[] = [{
      key: "run",
      label: workbenchTabTitle(session.tab, t),
      tone: "run",
    }];
    if (!session.runAddresses?.delivered) return items;
    items.push({ key: `view:${route.view}`, label: t(RUN_VIEW_LABELS[route.view]), tone: "run",
      icon: RUN_VIEW_ICONS[route.view] });
    const part = route.view === "plan"
      ? route.phase === null ? null
        : session.runAddresses.phases.find((phase) => phase.id === route.phase)?.name ?? route.phase
      : t(RUN_PART_LABELS[route.part]);
    if (part !== null) {
      items.push({ key: `address:${inspectionRouteKey(route)}`, label: part, tone: "run",
        icon: route.view === "results" && route.part === "batches" ? "arrow" : RUN_VIEW_ICONS[route.view] });
    }
    return items;
  }

  const fileRoot: InspectionRoute = {
    root: "file",
    file: overviewFileRoute(session.tab.targetKind),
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

  // A document page states its own trail, each crumb with the icon of the
  // level it stands for. Each crumb leads to the page the Session knows under
  // exactly that trail, when it knows one, and draws its level's icon in that
  // level's tone: the crumb's own, else the page it leads to, so a level the
  // Session has not opened still draws as itself.
  const view = session.document;
  const pageId = documentPageIdOfRoute(route.file, view.overview, view.descriptors);
  const page = pageId === null ? null : resolveDocumentPage(view, pageId);
  // A view of a page is one crumb past it, as a Run's Plans is past its Run,
  // so the page's own crumb leads back to the page (ADR-0178).
  const viewCrumbs: BreadcrumbItem[] = route.file.view === "bytes"
    ? [{ key: "view:bytes", label: t("document.bytesPage"), tone: "data", icon: "bytes" }]
    : [];
  if (!page || pageId === null || pageId === landingPageId(view.overview)) return [...items, ...viewCrumbs];
  const crumbs = page.breadcrumbs.length > 0
    ? page.breadcrumbs
    : [{ label: page.title, ...(page.icon === null ? {} : { icon: page.icon }) }];
  // A link may know only a placeholder title. Once the producer projects the
  // page, its delivered trail is the same authority used to draw that page
  // and its descendants, so returning through a crumb must use it too.
  const known = documentBreadcrumbPages(view);
  const landing = landingPageId(view.overview);
  return [...items, ...crumbs.map(({ label, icon }, index): BreadcrumbItem => {
    const current = index === crumbs.length - 1;
    const match = matchBreadcrumbPage(known, crumbs.slice(0, index + 1));
    const target = current ? known.find((candidate) => candidate.id === pageId)
      : match.kind === "matched" ? match.page : undefined;
    const visual = crumbVisual(boundIcon(icon) !== null
      ? icon
      : target?.icon);
    return {
      key: `crumb:${index}:${label}`,
      label,
      tone: visual.tone,
      icon: visual.icon,
      ...(!current && match.kind !== "matched" ? { ancestorResolution: match.kind } : {}),
      ...(target === undefined
        ? {}
        : target.deferredPage ? { deferredPage: target.deferredPage }
        : { route: { root: "file", file: documentFileRoute(session.tab.targetKind, target.id, landing) } }),
    };
  }), ...viewCrumbs];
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
