import { useI18n } from "../../i18n";
import { ResultGrid } from "../InspectorViews";
import { ParquetInlinePreview } from "../parquet/ParquetPageViews";
import { Tag } from "../primitives/Tag";
import { useWorkbenchLayout } from "../WorkbenchProjectionContext";
import { projectActiveResultsContext } from "./activeResultsContext";

/**
 * Read-only Tool projection of the active File Tab's current-data preview or
 * Latest Run, or the active Run Tab's immutable snapshot. Dock placement never
 * changes preview or Run ownership.
 */
export function ActiveResultsView() {
  const { formats, t } = useI18n();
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
        <div className="active-results-view__frame is-preview">
          <ParquetInlinePreview
            state={context.preview}
            scope={context.preview.scope}
            actions={session.actions}
            height="fill"
            showRowGroupColumn={context.showRowGroupColumn}
          />
        </div>
      </div>
    );
  }

  const { query } = context;
  const scrollKey = `tool:queryResults:${context.sessionId}:${query.runId}`;
  return (
    <div className="active-results-view" aria-label={t("results.ariaLabel")}>
      <div className="active-results-view__frame">
        <header>
          <div>
            <strong>{t(context.kind === "runSnapshot"
              ? "evidence.runSnapshot"
              : "evidence.latestRun")}</strong>
            <span>{t(context.kind === "runSnapshot"
              ? "results.runSnapshotSource"
              : "results.fileLatestSource", {
              source: context.sourceName,
              runId: query.runId,
            })} · {t("results.captureSummary", {
                captured: formats.number(query.rows.length),
                total: formats.number(query.totalRows),
              })}</span>
          </div>
          <Tag tone="accent">{t("results.boundedPreview")}</Tag>
        </header>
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
