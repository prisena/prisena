import { BUILD_FORMAT_PARQUET } from "../../buildSelection";
import { formatFileRouteIsRequestable, type FormatCapabilities, type FormatNativeActionProjection } from "../../formats/frontend/types";
import { useI18n } from "../../i18n";
import type { DeltaInspectorActions, DeltaInspectorData, DeltaTableRoute, InspectionRoute, InspectionSessionBinding, ParquetFileRoute, ParquetInspectorData } from "../../types";
import { addressedParquetSubjectKey, deltaRoute } from "../../workbench/inspectionRoute";
import { parquetFilePreviewScope } from "../../workbench/previewScope";
import { ParquetStructureView } from "../parquet/ParquetAccountPages";
import { pageDetailIsLoading, parquetArenaReads } from "../parquet/ParquetFileRouteView";
import { parquetQuickLookRoute } from "../parquet/quickLookParquet";
import { useQuickLookPicture } from "../quicklook/useQuickLookPicture";
import { formatActionIsPresented, FormatRouteFrame as StructureRoutePage } from "../workbench/FormatRouteFrame";
import { MemberStructurePendingCard } from "../workbench/MemberStructurePendingCard";
import { DeltaAccountRoutePage, DeltaActiveFilePage, deltaMemberClaims, DeltaOverviewPage } from "./DeltaStructureViews";
import { deltaQuickLookSubject } from "./quickLookDelta";

interface DeltaRoutePolicy {
  capabilities: FormatCapabilities;
  preview: FormatNativeActionProjection<"preview">;
  quickLook: FormatNativeActionProjection<"quickLook">;
  introspect: FormatNativeActionProjection<"pageIntrospect">;
}

interface DeltaFileRouteViewProps {
  session: InspectionSessionBinding;
  data: DeltaInspectorData;
  actions: DeltaInspectorActions;
  route: DeltaTableRoute;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  onNavigate(route: InspectionRoute): void;
  policy: DeltaRoutePolicy;
}

export function DeltaFileRouteView({
  session, data, actions, route, tableScroll,
  rememberTableScroll, onNavigate, policy,
}: DeltaFileRouteViewProps) {
  const { formats, t } = useI18n();
  // Hooks precede every Route branch. Member pages draw their own Parquet picture.
  const asked = deltaQuickLookSubject(route);
  const picture = useQuickLookPicture({
    subject: formatActionIsPresented(policy.quickLook) && asked?.fileReference === undefined
      ? asked?.subject ?? null : null,
    quickLook: data.quickLook,
    actions,
    expanded: session.ui.quickLookExpanded,
    hoverKey: session.ui.quickLookHover,
  });
  if (route.page === "overview") {
    return <DeltaOverviewPage data={data} picture={picture} onNavigate={onNavigate} />;
  }
  if (route.page !== "active-file" && route.page !== "cdf-file") {
    return <DeltaAccountRoutePage data={data} actions={actions} route={route} onNavigate={onNavigate} />;
  }
  const openMember = BUILD_FORMAT_PARQUET
    ? () => void actions.openMemberAsTarget(route.fileReference) : undefined;
  if (!route.within || !data.nested) {
    return (
      <DeltaActiveFilePage data={data} route={route} onOpenMember={openMember} onNavigate={onNavigate}>
        {route.within ? <MemberStructurePendingCard ui={session.ui} t={t} /> : undefined}
      </DeltaActiveFilePage>
    );
  }
  const page = route.within;
  const nested: ParquetInspectorData = {
    targetKind: "parquetFile", overview: null, quickLook: data.quickLook,
    ...data.nested, preview: data.preview, pageDetail: data.pageDetail, query: data.query,
  };
  const subjectKey = addressedParquetSubjectKey({ root: "file", file: deltaRoute(route) });
  if (!subjectKey) return null;
  const memberRoute = (within: ParquetFileRoute): InspectionRoute => ({
    root: "file", file: deltaRoute({ ...route, within }),
  });
  // Member-level claims use this file's declared totals, never the table's totals.
  const memberClaims = deltaMemberClaims({
    item: data.currentPage?.items.find((item) => item.kind === "activeFile" && item.value.fileReference === route.fileReference) ?? null,
    formats, t,
  });
  const content = (
    <ParquetStructureView
      quickLookAvailable={formatActionIsPresented(policy.quickLook)}
      canOpenRoute={(within) => formatFileRouteIsRequestable(policy.capabilities, deltaRoute({ ...route, within }))}
      hostClaims={memberClaims}
      data={nested}
      route={page}
      actions={actions}
      ownerKey={session.tab.tabId}
      subjectKey={subjectKey}
      fileReference={route.fileReference}
      quickLookExpanded={session.ui.quickLookExpanded}
      quickLookHover={session.ui.quickLookHover}
      onOpenQuickLookIdentity={(identity) => {
        const level = parquetQuickLookRoute(identity);
        if (level) onNavigate(memberRoute(level));
      }}
      reads={parquetArenaReads(session.ui, actions, page)}
      scrollTop={tableScroll}
      onScrollTopChange={rememberTableScroll}
      onOpenSchema={() => onNavigate(memberRoute({ page: "schema" }))}
      onOpenRowGroups={() => onNavigate(memberRoute({ page: "row-groups" }))}
      onOpenSchemaField={(fieldId) => onNavigate(memberRoute({ page: "schema-field", fieldId }))}
      onOpenStoredPayload={page.page === "page" ? () => onNavigate(memberRoute({
        page: "page-stored-payload", rowGroup: page.rowGroup,
        column: page.column, parquetPage: page.parquetPage,
      })) : undefined}
    />
  );
  const scope = page.page === "page-stored-payload" ? null : parquetFilePreviewScope(page);
  return (
    <DeltaActiveFilePage data={data} route={route} onOpenMember={openMember} onNavigate={onNavigate}>
      {scope ? (
        <StructureRoutePage
          previewAdmission={policy.preview}
          scope={scope}
          ui={session.ui}
          actions={actions}
          introspect={page.page === "page" ? {
            admission: policy.introspect,
            busy: pageDetailIsLoading(data.pageDetail, subjectKey, page.rowGroup, page.column, page.parquetPage),
            onInvoke: () => void actions.loadParquetPageDetail(page.rowGroup, page.column, page.parquetPage),
          } : undefined}
        >
          {content}
        </StructureRoutePage>
      ) : content}
    </DeltaActiveFilePage>
  );
}
