import { useI18n } from "../../i18n";
import { ResultGrid } from "../query/QueryViews";
import { useWorkbenchLayout } from "./WorkbenchProjectionContext";
import { ActiveRunResultContextRail } from "./ActiveDataContextRail";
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

  const { query } = context;
  const scrollKey = `tool:runResult:${context.sessionId}:${query.runId}`;
  return (
    <div className="data-tool-view" aria-label={t("runResult.ariaLabel")}>
      <DataToolFrame
        resizeLabel={t("dataTool.resizeContext")}
        rail={<ActiveRunResultContextRail context={context} />}
      >
        <div className="data-tool-view__grid">
          <ResultGrid
            key={`${context.tabId}:${query.runId}`}
            query={query}
            height="fill"
            scrollTop={scrollMemory.read(scrollKey)}
            onScrollTopChange={(scrollTop) => scrollMemory.write(scrollKey, scrollTop)}
          />
        </div>
      </DataToolFrame>
    </div>
  );
}
