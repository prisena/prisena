import { useI18n } from "../../i18n";
import { ParquetInlinePreview } from "../parquet/ParquetPageViews";
import { useWorkbenchLayout } from "../WorkbenchProjectionContext";
import { ActivePreviewContextRail } from "./ActiveDataContextRail";
import { projectActivePreviewContext } from "./activeTabTools";
import { DataToolFrame } from "./DataToolFrame";

/**
 * File-Tab-only projection of its one replace-in-place bounded Preview window.
 * It never resolves a Session's Latest successful Run.
 */
export function PreviewToolView() {
  const { t } = useI18n();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const context = projectActivePreviewContext(session);

  if (!context || session?.tab.kind !== "file") {
    return (
      <div className="data-tool-view is-empty" aria-label={t("preview.toolAriaLabel")}>
        <strong>{t("preview.toolEmptyTitle")}</strong>
        <p>{t("preview.toolEmptyMessage")}</p>
      </div>
    );
  }

  return (
    <div className="data-tool-view is-preview" aria-label={t("preview.toolAriaLabel")}>
      <DataToolFrame
        resizeLabel={t("dataTool.resizeContext")}
        rail={(
          <ActivePreviewContextRail
            context={context}
            onPageChange={(offset) => void session.actions.loadPreview(
              context.preview.scope,
              offset,
            )}
            onDismiss={session.actions.dismissPreview}
          />
        )}
      >
        <div className="data-tool-view__grid data-tool-view__grid--preview">
          <ParquetInlinePreview
            state={context.preview}
            actions={session.actions}
            height="fill"
            showRowGroupColumn={context.showRowGroupColumn}
          />
        </div>
      </DataToolFrame>
    </div>
  );
}
