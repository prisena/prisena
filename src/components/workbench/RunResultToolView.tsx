import { useI18n } from "../../i18n";
import { ArrowGrid } from "../table/ArrowGrid";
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
  // Every plugin's Run presents the same way: its rail and its Arrow rows.
  return (
    <div className="data-tool-view" aria-label={t("runResult.ariaLabel")}>
      <DataToolFrame
        resizeLabel={t("dataTool.resizeContext")}
        rail={<RunResultContextRail sourceName={context.sourceName} query={run} />}
      >
        <div className="data-tool-view__grid">
          <ArrowGrid
            key={`${context.tabId}:${run.runId}`}
            ariaLabel={t("results.ariaLabel")}
            table={run.table}
            columns={run.columns}
            cellCharacterLimit={run.coverage.cellCharacterLimit}
            height="fill"
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        </div>
      </DataToolFrame>
    </div>
  );
}
