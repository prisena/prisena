import type { KeyboardEvent, MouseEvent } from "react";
import { useI18n } from "../../i18n";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { useContextMenu } from "../overlays/ContextMenu";
import {
  elementContextMenuAnchor,
  isContextMenuKey,
  pointerContextMenuAnchor,
  type ContextMenuAnchor,
} from "../overlays/contextMenuModel";
import { activityBarContextMenuEntries } from "./workbenchContextMenus";
import { cx } from "../../shared/classNames";
import { BUILD_GENERATOR, BUILD_REMOTE_SOURCES } from "../../buildSelection";

export type WorkbenchActivity = "explorer" | "connections" | "generator";

const activities: readonly WorkbenchActivity[] = BUILD_REMOTE_SOURCES
  ? ["explorer", "connections", "generator"]
  : ["explorer", "generator"];

export function ActivityBar({
  activeActivity,
  explorerVisible,
  primarySidebarVisible,
  onSelectActivity,
  onToggleExplorer,
  onTogglePrimarySidebar,
  onOpenSettings,
}: {
  activeActivity: WorkbenchActivity;
  explorerVisible: boolean;
  /** The Primary Side Bar as the layout requests it; the menu's toggle reads and flips it. */
  primarySidebarVisible: boolean;
  onSelectActivity(activity: WorkbenchActivity): void;
  onToggleExplorer(): void;
  onTogglePrimarySidebar(): void;
  onOpenSettings(): void;
}) {
  const { t } = useI18n();
  const showContextMenu = useContextMenu();
  const activate = (activity: WorkbenchActivity) => {
    if (activity === "generator" && !BUILD_GENERATOR) return;
    if (activity === "explorer" && activeActivity === "explorer") {
      onToggleExplorer();
      return;
    }
    onSelectActivity(activity);
  };
  // Upstream's composite bar owns one menu for the whole rail (compositeBar.ts).
  // Focus returns to the item that was asked, or to the rail's selected item.
  const openContextMenu = (
    anchor: ContextMenuAnchor,
    source: Element | null,
    selectFirst = false,
  ) => {
    showContextMenu({
      anchor,
      selectFirst,
      label: t("contextMenu.activityBarAria"),
      returnFocusTo: () => source ?? document.getElementById(`activity-${activeActivity}`),
      entries: activityBarContextMenuEntries({
        activeActivity,
        explorerVisible,
        primarySidebarVisible,
        onSelectActivity,
        onTogglePrimarySidebar,
        t,
      }),
    });
  };
  const handleContextMenu = (event: MouseEvent<HTMLElement>) => {
    event.preventDefault();
    const source = event.target instanceof Element ? event.target.closest("button") : null;
    openContextMenu(pointerContextMenuAnchor(event), source);
  };
  const handleContextMenuKey = (event: KeyboardEvent<HTMLElement>) => {
    if (!isContextMenuKey(event) || !(event.target instanceof HTMLElement)) return;
    event.preventDefault();
    openContextMenu(elementContextMenuAnchor(event.target), event.target, true);
  };
  const handleKeyDown = (
    event: KeyboardEvent<HTMLButtonElement>,
    index: number,
  ) => {
    // The Generator Activity is always offered; without a selected Generate
    // plugin it stays visible and explains the missing capability.
    const next = event.key === "Home"
      ? 0
      : event.key === "End"
        ? activities.length - 1
        : event.key === "ArrowUp"
          ? Math.max(0, index - 1)
          : event.key === "ArrowDown"
            ? Math.min(activities.length - 1, index + 1)
            : null;
    if (next === null || next === index) return;
    event.preventDefault();
    const activity = activities[next];
    activate(activity);
    event.currentTarget.parentElement
      ?.querySelector<HTMLButtonElement>(`#activity-${activity}`)
      ?.focus();
  };

  return (
    <nav
      className="activity-bar"
      aria-label={t("shell.activityBar")}
      onContextMenu={handleContextMenu}
      onKeyDown={handleContextMenuKey}
    >
      <div
        className="activity-bar__views"
        role="tablist"
        aria-label={t("shell.activityBar")}
        aria-orientation="vertical"
      >
        <button
          id="activity-explorer"
          type="button"
          role="tab"
          aria-selected={activeActivity === "explorer"}
          tabIndex={activeActivity === "explorer" ? 0 : -1}
          className={cx(
            "activity-bar__item",
            (activeActivity === "explorer" && explorerVisible) && "is-active",
          )}
          aria-label={t("shell.explorerActivity")}
          title={t("shell.toggleExplorer")}
          onClick={() => activate("explorer")}
          onKeyDown={(event) => handleKeyDown(event, 0)}
        >
          <WorkbenchIcon name="explorer" />
        </button>
        {BUILD_REMOTE_SOURCES && <button
          id="activity-connections"
          type="button"
          role="tab"
          aria-selected={activeActivity === "connections"}
          tabIndex={activeActivity === "connections" ? 0 : -1}
          className={cx("activity-bar__item", activeActivity === "connections" && "is-active")}
          aria-label={t("connections.ariaLabel")}
          title={t("connections.title")}
          onClick={() => activate("connections")}
          onKeyDown={(event) => handleKeyDown(event, 1)}
        >
          <WorkbenchIcon name="connections" />
        </button>}
        <button
          id="activity-generator"
          type="button"
          role="tab"
          aria-selected={activeActivity === "generator"}
          tabIndex={activeActivity === "generator" ? 0 : -1}
          className={cx("activity-bar__item", activeActivity === "generator" && "is-active")}
          aria-label={t("shell.generatorActivity")}
          aria-disabled={!BUILD_GENERATOR}
          title={t(BUILD_GENERATOR ? "shell.generatorActivity" : "plugins.capabilityMissing")}
          aria-description={!BUILD_GENERATOR ? t("plugins.capabilityMissing") : undefined}
          onClick={() => activate("generator")}
          onKeyDown={(event) => handleKeyDown(event, activities.indexOf("generator"))}
        >
          <WorkbenchIcon name="generator" />
        </button>
      </div>
      {/* Settings is an application-wide surface rather than an Activity, so it
          sits below the view rail and stays outside the tablist. */}
      <div className="activity-bar__global">
        <button
          id="activity-settings"
          type="button"
          className="activity-bar__item"
          aria-label={t("settings.open")}
          title={`${t("settings.open")} (⌘,)`}
          onClick={onOpenSettings}
        >
          <WorkbenchIcon name="settings" />
        </button>
      </div>
    </nav>
  );
}
