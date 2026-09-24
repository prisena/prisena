import { useI18n } from "../../i18n";
import { renderPluginRunResult } from "../../formats/frontend/pluginRunPresentation";
import { isPluginRunSnapshot } from "../../workbench/pluginRunSlot";
import { ResultGrid } from "../query/QueryViews";
import { RunResultContextRail } from "../run/RunResultContextRail";
import { useWorkbenchLayout } from "./WorkbenchProjectionContext";
import { projectActiveRunContext } from "./activeRunContext";
import { DataToolFrame } from "./DataToolFrame";

/** Read-only projection of exactly the immutable result bound to a Run Tab. */
export function RunResultToolView() {
  const { t } = useI18n();
  const { paneMap, activePaneId, scrollMemory } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const context = projectActiveRunContext(session);

  if (!context) {
    return (
      <div className="data-tool-view is-empty" aria-label={t("runResult.ariaLabel")}>
        <strong>{t("runResult.emptyTitle")}</strong>
        <p>{t("runResult.emptyMessage")}</p>
      </div>
    );
  }

  const { run } = context;
  const scrollKey = `tool:runResult:${context.sessionId}:${run.runId}`;
  const scrollTop = scrollMemory.read(scrollKey);
  const onScrollTopChange = (next: number) => scrollMemory.write(scrollKey, next);
  const view = isPluginRunSnapshot(run)
    ? renderPluginRunResult(run, context.sourceName, context.tabId, scrollTop,
      onScrollTopChange)
    : {
        rail: <RunResultContextRail sourceName={context.sourceName} query={run} />,
        content: <ResultGrid key={`${context.tabId}:${run.runId}`} query={run}
          height="fill" scrollTop={scrollTop} onScrollTopChange={onScrollTopChange} />,
      };
  return (
    <div className="data-tool-view" aria-label={t("runResult.ariaLabel")}>
      <DataToolFrame
        resizeLabel={t("dataTool.resizeContext")}
        rail={view.rail}
      >
        <div className="data-tool-view__grid">
          {view.content}
        </div>
      </DataToolFrame>
    </div>
  );
}
