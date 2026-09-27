import { useLayoutEffect } from "react";
import { pluginRenderPerformance } from "../../api/pluginRenderPerformance";
import { useI18n } from "../../i18n";
import { inspectionPreviewScopeForRoute } from "../../workbench/previewScope";
import { openPreviewRowGroup } from "../parquet/ParquetPageViews";
import { DataActionButton } from "../primitives/DataActionButton";
import { useWorkbenchLayout } from "./WorkbenchProjectionContext";
import { ActivePreviewContextRail } from "./ActiveDataContextRail";
import { projectActivePreviewContext } from "./activeTabTools";
import { useFormatCapabilities } from "../../formats/frontend";
import { formatCallabilityMessageKey } from "./workerAvailabilityCopy";
import {
  FileDataToolFrame,
  useFileDataToolPresentation,
} from "./FileDataToolPresentation";

/** File-Tab-only projection of its one replace-in-place logical Preview slot. */
export function PreviewToolView() {
  const { t } = useI18n();
  const { metadataColumnsVisible, metadataVisible } = useFileDataToolPresentation();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const globalCapabilities = useFormatCapabilities();
  // A minimum-Open producer projects no data overview; the Session keeps its producer.
  const producer = session?.producer ?? session?.data.overview?.worker;
  const formatCapabilities = producer ? globalCapabilities.forProvider(producer) : globalCapabilities;
  const context = projectActivePreviewContext(session, formatCapabilities);
  const previewRenderKey = context && !context.preview.loading && context.preview.data !== null
    ? context.preview.requestId : undefined;
  useLayoutEffect(() => previewRenderKey
    ? pluginRenderPerformance.committed(previewRenderKey) : undefined, [previewRenderKey]);
  const previewFeedbackKey = session?.tab.kind === "file" && session.data.preview?.loading
    ? `feedback:${session.data.preview.requestId}` : undefined;
  useLayoutEffect(() => previewFeedbackKey
    ? pluginRenderPerformance.committed(previewFeedbackKey) : undefined, [previewFeedbackKey]);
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
  const frontend = formatCapabilities.frontendModule(session.data.targetKind);
  const dataPreview = frontend.pluginContributions.dataPreview;
  const PreviewLoading = dataPreview?.renderLoading;
  const admission = session.route.root === "file"
    ? frontend.projectPreview?.(session.route.file, formatCapabilities) : undefined;
  const unavailableReason = admission?.kind === "function" && admission.callability.state !== "requestable"
    ? t(formatCallabilityMessageKey(admission.callability))
    : admission?.kind === "notProvided"
      ? t("plugins.capabilityMissing") : undefined;
  // A route on which the producer says Preview does not apply (an Inspection
  // Document page reads its rows through its own blocks) offers no action.
  const previewAction = previewScope && admission?.kind !== "notApplicable"
    ? {
        busy: previewBusy,
        disabled: (session.ui.busy !== null && !previewBusy) || unavailableReason !== undefined,
        onInvoke: () => void session.actions.loadPreview(previewScope, 0),
      }
    : null;

  if (!context) {
    if (previewBusy && previewScope && PreviewLoading) {
      return <div className="data-tool-view is-preview" aria-label={t("preview.toolAriaLabel")}>
        <PreviewLoading scope={previewScope} />
      </div>;
    }
    return (
      <div className="data-tool-view is-empty" aria-label={t("preview.toolAriaLabel")}>
        <strong>{t(previewAction
          ? "preview.toolReadyTitle"
          : "preview.toolEmptyTitle")}</strong>
        <p>{unavailableReason ?? t(previewAction
          ? "preview.toolReadyMessage"
          : "preview.toolEmptyMessage")}</p>
        {previewAction && (
          <DataActionButton
            kind="preview"
            busy={previewAction.busy}
            disabled={previewAction.disabled}
            unavailableReason={unavailableReason}
            onInvoke={previewAction.onInvoke}
          />
        )}
      </div>
    );
  }
  const Preview = dataPreview?.render;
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
          {context.preview.loading && PreviewLoading
            ? <PreviewLoading scope={context.preview.scope} />
            : <Preview
            state={context.preview}
            actions={session.actions}
            height="fill"
            showRowGroupColumn={context.showRowGroupColumn}
            showMetadataColumns={metadataColumnsVisible}
            // The rail states this window and carries its Pager. Hidden, it
            // takes both away — so the table states its own, and only then.
            onPageChange={metadataVisible
              ? undefined
              : (offset) => void session.actions.loadPreview(
                  context.preview.scope,
                  offset,
                )}
            />}
        </div>
      </FileDataToolFrame>
    </div>
  );
}
