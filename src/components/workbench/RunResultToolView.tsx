import { runDisplayName } from "../../workbench/runDisplayName";
import { useI18n } from "../../i18n";
import { ArrowGrid } from "../table/ArrowGrid";
import { RunResultContextRail } from "../run/RunResultContextRail";
import { useWorkbenchLayout } from "./WorkbenchProjectionContext";
import { projectActiveRunContext } from "./activeRunContext";
import { DataToolFrame } from "./DataToolFrame";
import { ToolPage } from "./ToolPage";

/** Read-only projection of exactly the immutable result bound to a Run Tab. */
export function RunResultToolView() {
  const { t } = useI18n();
  const { paneMap, activePaneId, scrollMemory } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const context = projectActiveRunContext(session);

  if (!context) {
    return (
      <div className="data-tool-view" role="region" aria-label={t("runResult.ariaLabel")}>
        <ToolPage icon="results" title={t("shell.runResultView")}>
          <div className="tool-page__empty">
            <strong>{t("runResult.emptyTitle")}</strong>
            <p>{t("runResult.emptyMessage")}</p>
          </div>
        </ToolPage>
      </div>
    );
  }

  const { run } = context;
  const scrollKey = `tool:runResult:${context.sessionId}:${run.runId}`;
  const scrollTop = scrollMemory.read(scrollKey);
  const onScrollTopChange = (next: number) => scrollMemory.write(scrollKey, next);
  // Every plugin's Run presents the same way: its rail and its Arrow rows.
  return (
    <div className="data-tool-view" role="region" aria-label={t("runResult.ariaLabel")}>
      {/* The Run is the subject, named as the Run page names it; the source it
        * read is stated here because the rail has no scope trail to state it. */}
      <ToolPage icon="results" kind={t("shell.runResultView")} title={runDisplayName(run, t)} titleHint={run.runId} source={context.sourceName}>
        {(header) => (
          <DataToolFrame
            railHeader={header}
            resizeLabel={t("dataTool.resizeContext")}
            rail={<RunResultContextRail query={run} />}
          >
            <div className="data-tool-view__grid">
              <ArrowGrid
                key={`${context.tabId}:${run.runId}`}
                ariaLabel={t("results.ariaLabel")}
                table={run.table}
                gridRenderKey={run.runId}
                performanceKind="runResult"
                columns={run.columns}
                cellCharacterLimit={run.coverage.cellCharacterLimit}
                height="fill"
                scrollTop={scrollTop}
                onScrollTopChange={onScrollTopChange}
              />
            </div>
          </DataToolFrame>
        )}
      </ToolPage>
    </div>
  );
}
