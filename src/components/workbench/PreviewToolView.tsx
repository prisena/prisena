import { useI18n } from "../../i18n";
import { inspectionPreviewScopeForRoute } from "../../workbench/previewScope";
import { DataInlinePreview, openPreviewRowGroup } from "../parquet/ParquetPageViews";
import { DataActionButton } from "../primitives/DataActionButton";
import { useWorkbenchLayout } from "./WorkbenchProjectionContext";
import { ActivePreviewContextRail } from "./ActiveDataContextRail";
import { projectActivePreviewContext } from "./activeTabTools";
import { useFormatCapabilities } from "../../formats/frontend";
import {
  FileDataToolFrame,
  useFileDataToolPresentation,
} from "./FileDataToolPresentation";

/** File-Tab-only projection of its one replace-in-place logical Preview slot. */
export function PreviewToolView() {
  const { t } = useI18n();
  const {
    metadataColumnsVisible,
    metadataVisible,
    physicalRowsNoticeDismissed,
    setPhysicalRowsNoticeDismissed,
    logicalRowsNoticeDismissed,
    setLogicalRowsNoticeDismissed,
  } = useFileDataToolPresentation();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const formatCapabilities = useFormatCapabilities();
  const context = projectActivePreviewContext(session, formatCapabilities);
  const previewScope = session?.tab.kind === "file"
    ? inspectionPreviewScopeForRoute(session.route)
    : null;

  if (session?.tab.kind !== "file") {
    return (
      <div className="data-tool-view is-empty" aria-label={t("preview.toolAriaLabel")}>
        <strong>{t("preview.toolEmptyTitle")}</strong>
        <p>{t("preview.toolEmptyMessage")}</p>
      </div>
    );
  }

  const previewBusy = session.ui.busy === "preview";
  const previewAction = previewScope
    ? {
        busy: previewBusy,
        disabled: session.ui.busy !== null && !previewBusy,
        onInvoke: () => void session.actions.loadPreview(previewScope, 0),
      }
    : null;

  if (!context) {
    return (
      <div className="data-tool-view is-empty" aria-label={t("preview.toolAriaLabel")}>
        <strong>{t(previewAction
          ? "preview.toolReadyTitle"
          : "preview.toolEmptyTitle")}</strong>
        <p>{t(previewAction
          ? "preview.toolReadyMessage"
          : "preview.toolEmptyMessage")}</p>
        {previewAction && (
          <DataActionButton
            kind="preview"
            busy={previewAction.busy}
            disabled={previewAction.disabled}
            onInvoke={previewAction.onInvoke}
          />
        )}
      </div>
    );
  }
  const plugin = formatCapabilities.frontendModule(session.data.targetKind).pluginContributions;
  const Preview = plugin ? plugin.dataPreview?.render : DataInlinePreview;
  if (!Preview) throw new Error("The Session plugin has no data Preview contribution");
  return (
    <div className="data-tool-view is-preview" aria-label={t("preview.toolAriaLabel")}>
      <FileDataToolFrame
        view="preview"
        rail={(
          <ActivePreviewContextRail
            context={context}
            onPageChange={(offset) => void session.actions.loadPreview(
              context.preview.scope,
              offset,
            )}
            onDismiss={session.actions.dismissPreview}
            onOpenRowGroup={(rowGroup) => openPreviewRowGroup(rowGroup, session.actions)}
          />
        )}
      >
        <div className="data-tool-view__grid data-tool-view__grid--preview">
          <Preview
            state={context.preview}
            actions={session.actions}
            targetKind={session.data.targetKind}
            height="fill"
            showRowGroupColumn={context.showRowGroupColumn}
            showMetadataColumns={metadataColumnsVisible}
            logicalRowsNoticeDismissed={logicalRowsNoticeDismissed}
            onDismissLogicalRowsNotice={() => setLogicalRowsNoticeDismissed(true)}
            physicalRowsNoticeDismissed={physicalRowsNoticeDismissed}
            onDismissPhysicalRowsNotice={() => setPhysicalRowsNoticeDismissed(true)}
            // The rail states this window and carries its Pager. Hidden, it
            // takes both away — so the table states its own, and only then.
            onPageChange={metadataVisible
              ? undefined
              : (offset) => void session.actions.loadPreview(
                  context.preview.scope,
                  offset,
                )}
          />
        </div>
      </FileDataToolFrame>
    </div>
  );
}
