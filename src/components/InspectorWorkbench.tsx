import { useI18n } from "../i18n";
import type { WorkbenchProps } from "../types";
import {
  AppChrome,
  DetailInspector,
  QueryEditor,
  SectionView,
  SideNavigator,
} from "./InspectorViews";

export function InspectorWorkbench({ data, ui, actions }: WorkbenchProps) {
  const { t } = useI18n();
  const sourceSummary = data.overview
    ? t("session.sourceSummary", {
        rowGroups: data.overview.rowGroupCount,
        leaves: data.overview.leafColumnCount,
      })
    : t("session.openHint");

  return (
    <div className="inspector-workbench">
      <AppChrome data={data} ui={ui} actions={actions} />
      <div className="workbench-grid">
        <aside className="workbench-sidebar">
          <div className="sidebar-source">
            <span>{t("session.kicker")}</span>
            <strong>{data.overview?.sourceName ?? t("session.noSource")}</strong>
            <small>{sourceSummary}</small>
          </div>
          <SideNavigator active={ui.activeSection} onSelect={actions.selectSection} query={data.query} />
        </aside>
        <main className="workbench-main">
          <div className="document-bar">
            <div className="document-tab is-active">
              <span className="document-icon">P</span>
              {data.overview?.sourceName ?? t("session.welcome")}
              <i />
            </div>
            {data.query && (
              <button className="document-tab" onClick={() => actions.selectSection("plan")}>
                <span className="document-icon is-run">R</span>
                {data.query.runId}
              </button>
            )}
          </div>
          <div className="workbench-content">
            <SectionView section={ui.activeSection} data={data} ui={ui} actions={actions} />
          </div>
          {ui.activeSection !== "query" && data.overview && (
            <div className="console-drawer">
              <QueryEditor query={data.query} busy={ui.busy === "query"} onRun={actions.runQuery} compact />
            </div>
          )}
        </main>
        <DetailInspector data={data} ui={ui} />
      </div>
    </div>
  );
}
