import { BUILD_FORMAT_ORC, BUILD_FORMAT_PAIMON, BUILD_FORMAT_ICEBERG } from "../../buildSelection";
import { useI18n } from "../../i18n";
import { OrcPhysicalEntriesView } from "../orc/OrcPhysicalEntriesView";
import { ParquetPageDecodedEntriesView } from "../parquet/ParquetDetailInspector";
import { useWorkbenchLayout } from "./WorkbenchProjectionContext";
import {
  ActiveOrcStreamDetailContextRail,
  ActivePageDetailContextRail,
} from "./ActiveDataContextRail";
import { projectActivePhysicalEntriesContext } from "./activeTabTools";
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
  const context = projectActivePhysicalEntriesContext(session, formatCapabilities);

  if (!context || !session) return null;
  const state = context.detailState;
  const isPage = context.kind === "pageDetail";
  // The rail and the entries table page the same bounded Introspect window, so
  // they advance it through one callback rather than two that could disagree.
  const orcContext = context.kind === "orcStreamDetail" ? context : null;
  const introspectStreamPage = (offset: number) => {
    if (!orcContext) return;
    if (
      session.actions.targetKind !== "orcFile"
      && session.actions.targetKind !== "paimonTable"
      && session.actions.targetKind !== "icebergTable"
    ) return;
    void session.actions.introspectOrcStream(
      orcContext.stripe,
      orcContext.stream,
      offset,
    );
  };
  return (
    <div
      className="data-tool-view is-physical-entries"
      aria-label={t(isPage
        ? "pages.detailDecodedAria"
        : "orc.physicalEntriesAria")}
    >
      <FileDataToolFrame view="physicalEntries" rail={(
        isPage
          ? (
              <ActivePageDetailContextRail
                context={context}
                onDismiss={session.actions.targetKind === "parquetFile"
                  || session.actions.targetKind === "paimonTable"
                  || session.actions.targetKind === "icebergTable"
                  || session.actions.targetKind === "deltaTable"
                  || session.actions.targetKind === "hudiTable"
                  ? session.actions.dismissPageDetail
                  : () => {}}
              />
            )
          : (BUILD_FORMAT_ORC || BUILD_FORMAT_PAIMON || BUILD_FORMAT_ICEBERG) && (
              <ActiveOrcStreamDetailContextRail
                context={context}
                onPageChange={introspectStreamPage}
                onDismiss={() => {
                  if (
                    session.actions.targetKind === "orcFile"
                    || session.actions.targetKind === "paimonTable"
                    || session.actions.targetKind === "icebergTable"
                  ) session.actions.dismissOrcStreamDetail();
                }}
              />
            )
      )}>
        <div className="data-tool-view__grid data-tool-view__grid--preview">
          {state.loading ? (
            <WorkbenchLoadingState
              className="is-physical-entries"
              title={t(isPage
                ? "introspect.loadingTitle"
                : "orc.streamDetailLoadingTitle")}
              message={t(isPage
                ? "pages.detailLoading"
                : "orc.streamDetailLoadingMessage")}
            />
          ) : state.error ? (
            <div className="preview-tool-surface__state is-error" role="alert">
              <strong>{t(isPage
                ? "pages.detailFailed"
                : "orc.streamDetailFailed")}</strong>
              <span>{state.error}</span>
            </div>
          ) : state.data ? (
            context.kind === "pageDetail"
              ? (
                  <ParquetPageDecodedEntriesView
                    detail={context.detailState.data!}
                    height="fill"
                    showMetadataColumns={metadataColumnsVisible}
                  />
                )
              : (BUILD_FORMAT_ORC || BUILD_FORMAT_PAIMON || BUILD_FORMAT_ICEBERG) && (
                  <OrcPhysicalEntriesView
                    detail={context.detailState.data!}
                    height="fill"
                    showMetadataColumns={metadataColumnsVisible}
                    onPageChange={introspectStreamPage}
                  />
                )
          ) : null}
        </div>
      </FileDataToolFrame>
    </div>
  );
}
