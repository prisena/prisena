import { useState } from "react";
import { useI18n } from "../../i18n";
import type { InspectionRoute } from "../../types";
import { InspectionSessionOutline } from "./InspectionSessionOutline";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import {
  useWorkbenchActions,
  useWorkbenchLayout,
} from "./WorkbenchProjectionContext";
import { inspectionNavigationLabels } from "./inspectionNavigationLabels";
import { workbenchTabTitle } from "./workbenchTabPresentation";
import { PlanNodeInspector } from "../plan/PlanNodeInspector";
import {
  usePlanInspectorProjection,
  resolvePlanInspectorEvidence,
} from "../plan/PlanInspectorProjectionContext";
import { cx } from "../../shared/classNames";
import { isPluginRunSnapshot } from "../../workbench/pluginRunSlot";
import { renderPluginRunOutlineDetail } from "../../formats/frontend/pluginRunPresentation";

const SHARED_OUTLINE_ID = "shared-active-tab-outline";

/**
 * One Tool-surface projection of the active Pane's active Tab. It owns only
 * its collapsed presentation state; typed navigation still enters the
 * Workspace action seam and the reducer remains the Route authority.
 */
export function SharedTabOutline({
  showHeader = true,
  expanded: controlledExpanded,
  onExpandedChange,
}: {
  showHeader?: boolean;
  expanded?: boolean;
  onExpandedChange?(expanded: boolean): void;
} = {}) {
  const { t } = useI18n();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const workspaceActions = useWorkbenchActions();
  const [localExpanded, setLocalExpanded] = useState(true);
  const expanded = controlledExpanded ?? localExpanded;
  const setExpanded = (next: boolean) => {
    if (controlledExpanded === undefined) setLocalExpanded(next);
    onExpandedChange?.(next);
  };
  const activePane = paneMap.get(activePaneId);
  const session = activePane?.activeSession ?? null;
  // A generation Tab is active but has no tree: the header still names it,
  // and the body says why nothing is under it rather than "no active tab".
  const generation = activePane?.activeGeneration ?? null;
  // Only the content-only body reads this. The header above is behind
  // `showHeader`, which the Tool View — this component's one caller — always
  // passes as false, so a branch there would state a case nothing can reach.
  const openingTab = activePane?.tabs.find((tab) => tab.tabId === activePane.activeTabId && tab.kind === "opening");
  const planSelection = usePlanInspectorProjection(session?.tab.tabId ?? null);
  const snapshot = session?.runSnapshot ?? null;
  const privateRun = snapshot && isPluginRunSnapshot(snapshot) ? snapshot : null;
  const pluginOutlineDetail = privateRun
    && session?.route.root === "run" && session.route.page === "plugin"
      ? renderPluginRunOutlineDetail(privateRun, session.route, planSelection)
      : null;
  const planInspector = session
    && !privateRun
    && session.tab.kind === "run"
    && session.route.root === "run"
    && session.route.page === "plans"
    && session.data.query !== null
    ? resolvePlanInspectorEvidence(session.data.query, planSelection)
    : null;
  const visible = expanded && session !== null;
  const navigate = (route: InspectionRoute) => {
    if (!session || session.tab.closing) return;
    workspaceActions.navigate(session.tab.tabId, route);
  };

  return (
    <section
      className={cx(
        "shared-tab-outline",
        !showHeader && "is-content-only",
        visible && "is-expanded",
      )}
      aria-label={t("workspace.outlineHeading")}
    >
      {showHeader && (
        <header>
          <button
            type="button"
            aria-controls={SHARED_OUTLINE_ID}
            aria-expanded={visible}
            disabled={!session}
            onClick={() => setExpanded(!expanded)}
          >
            <span className={visible ? "is-expanded" : ""} aria-hidden="true">
              <WorkbenchIcon name="chevron" />
            </span>
            <strong>{t("workspace.outlineHeading")}</strong>
          </button>
          <small title={session ? workbenchTabTitle(session.tab, t) : generation ? workbenchTabTitle(generation, t) : undefined}>
            {session
              ? workbenchTabTitle(session.tab, t)
              : generation
                ? workbenchTabTitle(generation, t)
                : t("workspace.outlineNoActiveTab")}
          </small>
        </header>
      )}
      <div
        id={SHARED_OUTLINE_ID}
        className={planInspector || pluginOutlineDetail ? "has-plan-inspector" : undefined}
        hidden={!visible}
      >
        {session && (
          <InspectionSessionOutline
            className="shared-tab-outline__tree"
            session={session}
            labels={inspectionNavigationLabels(session, t)}
            onNavigate={navigate}
          />
        )}
        {planInspector && (
          <div className="shared-tab-outline__plan-inspector">
            <PlanNodeInspector
              artifact={planInspector.artifact}
              node={planInspector.node}
              tabIndex={0}
            />
          </div>
        )}
        {pluginOutlineDetail && (
          <div className="shared-tab-outline__plan-inspector">
            {pluginOutlineDetail}
          </div>
        )}
      </div>
      {!showHeader && !session && (
        <p className="shared-tab-outline__empty">
          {openingTab?.kind === "opening"
            ? t(openingTab.failure !== null ? "workspace.openOutlineFailed" : "workspace.openOutlinePending")
            : t(generation ? "workspace.outlineNoOutline" : "workspace.outlineNoActiveTab")}
        </p>
      )}
    </section>
  );
}
