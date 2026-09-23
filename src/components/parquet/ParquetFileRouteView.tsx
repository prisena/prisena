import type {
  InspectionPageDetailState,
  InspectionRoute,
  InspectionSessionBinding,
  ParquetFileRoute,
  ParquetInspectorActions,
  ParquetInspectorData,
} from "../../types";
import {
  addressedParquetSubjectKey,
  parquetRoute,
  routeToParquetLevel,
} from "../../workbench/inspectionRoute";
import { parquetFilePreviewScope } from "../../workbench/previewScope";
import {
  formatFileRouteIsRequestable,
  isRequestableCallability,
  type FormatCapabilities,
  type FormatNativeActionProjection,
} from "../../formats/frontend/types";
import {
  ParquetStructureView,
  type ParquetArenaReads,
} from "./ParquetAccountPages";
import { parquetQuickLookRoute } from "./quickLookParquet";
import {
  FormatRouteFrame,
  formatActionIsPresented,
} from "../workbench/FormatRouteFrame";
import { useI18n } from "../../i18n";
import { formatCallabilityMessageKey } from "../workbench/workerAvailabilityCopy";

export interface ParquetFileRouteViewProps {
  tabId: string;
  ui: InspectionSessionBinding["ui"];
  data: ParquetInspectorData;
  actions: ParquetInspectorActions;
  page: ParquetFileRoute;
  route: InspectionRoute;
  formatCapabilities: FormatCapabilities;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  onNavigate(route: InspectionRoute): void;
  projectPreview(
    capabilities: FormatCapabilities,
    route: ParquetFileRoute,
  ): FormatNativeActionProjection<"preview">;
  projectQuickLook(
    capabilities: FormatCapabilities,
    route: ParquetFileRoute,
  ): FormatNativeActionProjection<"quickLook">;
  projectPageIntrospect(
    capabilities: FormatCapabilities,
    route: ParquetFileRoute,
  ): FormatNativeActionProjection<"pageIntrospect">;
}

/** Complete standalone Parquet File-route presentation owned by its module. */
export function ParquetFileRouteView({
  tabId,
  ui,
  data,
  actions,
  page,
  route,
  formatCapabilities,
  tableScroll,
  rememberTableScroll,
  onNavigate,
  projectPreview,
  projectQuickLook,
  projectPageIntrospect,
}: ParquetFileRouteViewProps) {
  const { t } = useI18n();
  const subjectKey = addressedParquetSubjectKey(route);
  if (!subjectKey) return null;
  const previewScope = page.page === "page-stored-payload"
    ? null
    : parquetFilePreviewScope(page);
  const pageIntrospectAdmission = projectPageIntrospect(formatCapabilities, page);
  const canOpenRoute = (destination: ParquetFileRoute) => (
    formatFileRouteIsRequestable(formatCapabilities, parquetRoute(destination))
  );
  const schemaAvailable = canOpenRoute({ page: "schema" });
  const rowGroupsAvailable = canOpenRoute({ page: "row-groups" });
  const metadata = formatCapabilities.capability("parquet.schema").callability;
  const query = formatCapabilities.projectQuery("parquetFile");
  const queryAvailable = query.kind === "function" && isRequestableCallability(query.callability);
  const leadingActions = page.page === "overview" ? <>
    <button type="button" className="data-action-button" disabled={!schemaAvailable}
      title={schemaAvailable ? t("plugins.metadataPreview") : t(formatCallabilityMessageKey(metadata))}
      aria-description={!schemaAvailable ? t(formatCallabilityMessageKey(metadata)) : undefined}
      onClick={() => { if (schemaAvailable) onNavigate({ root: "file", file: parquetRoute({ page: "schema" }) }); }}>
      {t("plugins.metadataPreview")}
    </button>
    <button type="button" className="data-action-button" disabled={!queryAvailable}
      title={queryAvailable ? t("plugins.query") : t(query.kind === "function" ? formatCallabilityMessageKey(query.callability) : "plugins.capabilityMissing")}
      aria-description={!queryAvailable ? t(query.kind === "function" ? formatCallabilityMessageKey(query.callability) : "plugins.capabilityMissing") : undefined}
      onClick={() => { if (queryAvailable) onNavigate({ root: "query" }); }}>{t("plugins.query")}</button>
  </> : undefined;
  const routeContent = (
    <ParquetStructureView
      data={data}
      route={page}
      actions={actions}
      ownerKey={tabId}
      subjectKey={subjectKey}
      quickLookExpanded={ui.quickLookExpanded}
      quickLookHover={ui.quickLookHover}
      quickLookAvailable={formatActionIsPresented(projectQuickLook(
        formatCapabilities,
        page,
      ))}
      canOpenRoute={canOpenRoute}
      onOpenQuickLookIdentity={(identity) => {
        const level = parquetQuickLookRoute(identity);
        if (level) onNavigate({ root: "file", file: parquetRoute(level) });
      }}
      reads={parquetArenaReads(ui, actions, page)}
      scrollTop={tableScroll}
      onScrollTopChange={rememberTableScroll}
      onOpenSchema={schemaAvailable ? () => onNavigate({
        root: "file",
        file: parquetRoute({ page: "schema" }),
      }) : undefined}
      onOpenRowGroups={rowGroupsAvailable ? () => onNavigate({
        root: "file",
        file: parquetRoute({ page: "row-groups" }),
      }) : undefined}
      onOpenSchemaField={schemaAvailable ? (fieldId) => onNavigate({
        root: "file",
        file: parquetRoute({ page: "schema-field", fieldId }),
      }) : undefined}
      onOpenStoredPayload={page.page === "page"
        && formatActionIsPresented(pageIntrospectAdmission)
        ? () => onNavigate(routeToParquetLevel(route, {
            page: "page-stored-payload",
            rowGroup: page.rowGroup,
            column: page.column,
            parquetPage: page.parquetPage,
          }))
        : undefined}
    />
  );
  if (!previewScope) return routeContent;
  return (
    <FormatRouteFrame
      showUnavailableActions
      leadingActions={leadingActions}
      scope={previewScope}
      ui={ui}
      actions={actions}
      previewAdmission={projectPreview(formatCapabilities, page)}
      introspect={page.page === "page"
        ? {
            admission: pageIntrospectAdmission,
            busy: pageDetailIsLoading(
              data.pageDetail,
              subjectKey,
              page.rowGroup,
              page.column,
              page.parquetPage,
            ),
            onInvoke: () => void actions.loadParquetPageDetail(
              page.rowGroup,
              page.column,
              page.parquetPage,
            ),
          }
        : undefined}
    >
      {routeContent}
    </FormatRouteFrame>
  );
}

export function pageDetailIsLoading(
  state: InspectionPageDetailState | null,
  subjectKey: string,
  rowGroup: number,
  column: number,
  page: number,
) {
  return Boolean(
    state?.loading
    && state.subjectKey === subjectKey
    && state.rowGroup === rowGroup
    && state.column === column
    && state.page === page,
  );
}

export function parquetArenaReads(
  ui: InspectionSessionBinding["ui"],
  actions: InspectionSessionBinding["actions"],
  route: ParquetFileRoute | null,
): ParquetArenaReads {
  const settled = { kind: "settled" } as const;
  const reads: ParquetArenaReads = {
    rowGroups: settled,
    columnChunks: settled,
    pages: settled,
  };
  const arena = ui.busy === "row-groups"
    ? "rowGroups" as const
    : ui.busy === "columns"
      ? "columnChunks" as const
      : ui.busy === "pages"
        ? "pages" as const
        : null;
  if (arena) return { ...reads, [arena]: { kind: "reading" } };
  if (ui.error && ui.errorCategory === "metadata") {
    const failed = {
      kind: "failed" as const,
      error: ui.error,
      retry: () => void retryParquetArena(actions, route),
    };
    if (route?.page === "row-groups" || route?.page === "overview") {
      return { ...reads, rowGroups: failed };
    }
    if (route?.page === "row-group") return { ...reads, columnChunks: failed };
    if (route?.page === "column-chunk") return { ...reads, pages: failed };
  }
  return reads;
}

function retryParquetArena(
  actions: InspectionSessionBinding["actions"],
  route: ParquetFileRoute | null,
): void {
  if (
    actions.targetKind !== "parquetFile"
    && actions.targetKind !== "paimonTable"
    && actions.targetKind !== "icebergTable"
    && actions.targetKind !== "deltaTable"
    && actions.targetKind !== "hudiTable"
  ) return;
  if (!route) return;
  if (route.page === "row-groups" || route.page === "overview") {
    void actions.loadRowGroupPage(0);
    return;
  }
  if (route.page === "row-group") {
    void actions.loadColumnChunkPage(route.rowGroup, 0);
    return;
  }
  if (route.page === "column-chunk") {
    void actions.loadParquetPagePage(route.rowGroup, route.column, 0);
  }
}
