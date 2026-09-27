import { useI18n } from "../../i18n";
import { ParquetPageDecodedEntriesView } from "../parquet/ParquetDetailInspector";
import { useWorkbenchLayout } from "./WorkbenchProjectionContext";
import { ActivePageDetailContextRail } from "./ActiveDataContextRail";
import { projectActivePageDetailContext } from "./activeTabTools";
import { useFormatCapabilities } from "../../formats/frontend";
import {
  FileDataToolFrame,
  useFileDataToolPresentation,
} from "./FileDataToolPresentation";
import { WorkbenchLoadingState } from "./WorkbenchLoadingState";

/** Explicit format-native Introspect projection, separate from logical Preview. */
export function PhysicalEntriesToolView() {
  const { t } = useI18n();
  const { metadataColumnsVisible } = useFileDataToolPresentation();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const formatCapabilities = useFormatCapabilities();
  const context = projectActivePageDetailContext(session, formatCapabilities);

  if (!context || !session) return null;
  const state = context.detailState;
  return (
    <div
      className="data-tool-view is-physical-entries"
      aria-label={t("pages.detailDecodedAria")}
    >
      <FileDataToolFrame view="physicalEntries" rail={(
        <ActivePageDetailContextRail
          context={context}
          onDismiss={session.actions.dismissPageDetail}
        />
      )}>
        <div className="data-tool-view__grid data-tool-view__grid--preview">
          {state.loading ? (
            <WorkbenchLoadingState
              className="is-physical-entries"
              title={t("introspect.loadingTitle")}
              message={t("pages.detailLoading")}
            />
          ) : state.error ? (
            <div className="preview-tool-surface__state is-error" role="alert">
              <strong>{t("pages.detailFailed")}</strong>
              <span>{state.error}</span>
            </div>
          ) : state.data ? (
            <ParquetPageDecodedEntriesView
              detail={state.data}
              height="fill"
              showMetadataColumns={metadataColumnsVisible}
            />
          ) : null}
        </div>
      </FileDataToolFrame>
    </div>
  );
}
