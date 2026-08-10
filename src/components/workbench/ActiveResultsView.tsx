import { useI18n } from "../../i18n";
import { ResultGrid } from "../InspectorViews";
import {
  ParquetInlinePreview,
  ParquetPreviewControls,
} from "../parquet/ParquetPageViews";
import { useWorkbenchLayout } from "../WorkbenchProjectionContext";
import { ActiveResultsContextRail } from "./ActiveResultsContextRail";
import { projectActiveResultsContext } from "./activeResultsContext";

/**
 * Read-only Tool projection of the active File Tab's current-data preview or
 * Latest Run, or the active Run Tab's immutable snapshot. Dock placement never
 * changes preview or Run ownership.
 */
export function ActiveResultsView() {
  const { t } = useI18n();
  const { paneMap, activePaneId, scrollMemory } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const context = projectActiveResultsContext(session);

  if (!context) {
    return (
      <div className="active-results-view is-empty" aria-label={t("results.ariaLabel")}>
        <strong>{t("results.toolEmptyTitle")}</strong>
        <p>{t("results.toolEmptyMessage")}</p>
      </div>
    );
  }

  if (context.kind === "filePreview") {
    if (!session || session.tab.kind !== "file") return null;
    return (
      <div className="active-results-view is-preview" aria-label={t("results.ariaLabel")}>
        <div className="active-results-view__frame">
          <ActiveResultsContextRail
            context={context}
            controls={(
              <ParquetPreviewControls
                state={context.preview}
                scope={context.preview.scope}
                actions={session.actions}
              />
            )}
          />
          <div className="active-results-view__grid active-results-view__grid--preview">
            <ParquetInlinePreview
              state={context.preview}
              scope={context.preview.scope}
              actions={session.actions}
              height="fill"
              showRowGroupColumn={context.showRowGroupColumn}
            />
          </div>
        </div>
      </div>
    );
  }

  const { query } = context;
  const scrollKey = `tool:queryResults:${context.sessionId}:${query.runId}`;
  return (
    <div className="active-results-view" aria-label={t("results.ariaLabel")}>
      <div className="active-results-view__frame">
        <ActiveResultsContextRail context={context} />
        <div className="active-results-view__grid">
          <ResultGrid
            key={`${context.tabId}:${query.runId}`}
            query={query}
            height="fill"
            scrollTop={scrollMemory.read(scrollKey)}
            onScrollTopChange={(scrollTop) => scrollMemory.write(scrollKey, scrollTop)}
          />
        </div>
      </div>
    </div>
  );
}
