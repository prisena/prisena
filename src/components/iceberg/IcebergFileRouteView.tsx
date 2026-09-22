import { BUILD_FORMAT_PARQUET, isBuiltInspectionFormat } from "../../buildSelection";
import { useI18n } from "../../i18n";
import type {
  AvroFileEvidence,
  AvroInspectorData,
  IcebergFileIdentityItem,
  IcebergInspectorActions,
  IcebergInspectorData,
  IcebergTableRoute,
  InspectionRoute,
  InspectionSessionBinding,
  OrcFileEvidence,
  OrcInspectorData,
  ParquetInspectorData,
} from "../../types";
import {
  addressedParquetSubjectKey,
  icebergRoute,
  routeToParquetLevel,
} from "../../workbench/inspectionRoute";
import { parquetFilePreviewScope } from "../../workbench/previewScope";
import { ParquetStructureView } from "../parquet/ParquetAccountPages";
import {
  pageDetailIsLoading,
  parquetArenaReads,
} from "../parquet/ParquetFileRouteView";
import { parquetQuickLookRoute } from "../parquet/quickLookParquet";
import { useQuickLookPicture } from "../quicklook/useQuickLookPicture";
import {
  OrcStoredPayloadView,
  OrcStructureView,
} from "../orc/OrcStructureViews";
import {
  AvroStoredPayloadView,
  AvroStructureView,
} from "../avro/AvroStructureViews";
import {
  FormatRouteFrame,
  formatActionIsPresented,
} from "../workbench/FormatRouteFrame";
import { MemberStructurePendingCard } from "../workbench/MemberStructurePendingCard";
import {
  IcebergAccountRoutePage,
  IcebergFileIdentityPage,
  icebergMemberClaims,
  IcebergOverviewPage,
} from "./IcebergStructureViews";
import { icebergQuickLookSubject } from "./quickLookIceberg";
import {
  type FormatCapabilities,
  type FormatNativeActionProjection,
} from "../../formats/frontend/types";

export interface IcebergFileRouteViewProps {
  session: InspectionSessionBinding & {
    data: IcebergInspectorData;
    actions: IcebergInspectorActions;
  };
  route: IcebergTableRoute;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  onNavigate(route: InspectionRoute): void;
  formatCapabilities: FormatCapabilities;
  projectPreview(
    capabilities: FormatCapabilities,
    route: IcebergTableRoute,
  ): FormatNativeActionProjection<"preview">;
  projectPageIntrospect(
    capabilities: FormatCapabilities,
    route: IcebergTableRoute,
  ): FormatNativeActionProjection<"pageIntrospect">;
  projectStreamIntrospect(
    capabilities: FormatCapabilities,
    route: IcebergTableRoute,
  ): FormatNativeActionProjection<"streamIntrospect">;
  projectBlockDetail(
    capabilities: FormatCapabilities,
    route: IcebergTableRoute,
  ): FormatNativeActionProjection<"blockDetail">;
}

/** Complete Iceberg File-route presentation, including its private child readers. */
export function IcebergFileRouteView({
  session,
  route,
  tableScroll,
  rememberTableScroll,
  onNavigate,
  formatCapabilities,
  projectPreview,
  projectPageIntrospect,
  projectStreamIntrospect,
  projectBlockDetail,
}: IcebergFileRouteViewProps) {
  const { data, actions } = session;
  const { formats, t } = useI18n();
  const asked = icebergQuickLookSubject(route);
  const picture = useQuickLookPicture({
    subject: asked && asked.fileReference === undefined ? asked.subject : null,
    quickLook: data.quickLook,
    actions,
    expanded: session.ui.quickLookExpanded,
    hoverKey: session.ui.quickLookHover,
  });
  const previewAdmission = projectPreview(formatCapabilities, route);
  const streamIntrospect = projectStreamIntrospect(formatCapabilities, route);
  const blockDetail = projectBlockDetail(formatCapabilities, route);
  if (route.page === "overview") {
    return <IcebergOverviewPage data={data} picture={picture} onNavigate={onNavigate} />;
  }
  if (route.page !== "file-identity") {
    return (
      <IcebergAccountRoutePage
        data={data}
        actions={actions}
        route={route}
        onNavigate={onNavigate}
      />
    );
  }
  const memberRoute = (
    next: Partial<Extract<IcebergTableRoute, { page: "file-identity" }>>,
  ): InspectionRoute => ({
    root: "file",
    file: icebergRoute({ ...route, ...next, page: "file-identity" }),
  });
  const addressedIdentity = data.currentPage?.kind === "fileIdentities"
    ? data.currentPage.items.find((item): item is IcebergFileIdentityItem => (
        item.kind === "fileIdentity" && item.fileIdentityRef === route.identityRef
      )) ?? null
    : null;
  const memberClaims = icebergMemberClaims({ identity: addressedIdentity, formats, t });
  const inspectMember = route.fileFormat === "orc"
    ? () => onNavigate(memberRoute({
        within: null,
        physical: { kind: "orcFile", page: { page: "overview" } },
      }))
    : route.fileFormat === "avro"
      ? () => onNavigate(memberRoute({
          within: null,
          physical: { kind: "avroFile", page: { page: "overview" } },
        }))
      : route.fileFormat === "parquet"
        ? () => onNavigate(memberRoute({
            within: { page: "row-groups" },
            physical: null,
          }))
        : undefined;
  if (!route.within && !route.physical) {
    return (
      <IcebergFileIdentityPage
        data={data}
        route={route}
        onInspectMember={inspectMember}
        onOpenMember={route.fileRef && isBuiltInspectionFormat(route.fileFormat ?? "unknown")
          ? () => void actions.openMemberAsTarget(route.fileRef!)
          : undefined}
      />
    );
  }
  if (route.physical?.kind === "orcFile") {
    const page = route.physical.page;
    const nested = data.nestedOrc;
    if (!nested) {
      return (
        <IcebergFileIdentityPage data={data} route={route}>
          <MemberStructurePendingCard ui={session.ui} t={t} />
        </IcebergFileIdentityPage>
      );
    }
    const orcData: OrcInspectorData & { fileEvidence: OrcFileEvidence | null } = {
      targetKind: "orcFile",
      overview: null,
      quickLook: data.quickLook,
      ...nested,
      query: data.query,
    };
    if (page.page === "stream-stored-payload") {
      return <OrcStoredPayloadView data={orcData} stripe={page.stripe} stream={page.stream} />;
    }
    return (
      <FormatRouteFrame
        scope={{ kind: "file" }}
        ui={session.ui}
        actions={actions}
        previewAdmission={previewAdmission}
        introspect={page.page === "stream"
          ? {
              admission: streamIntrospect,
              busy: orcData.streamDetail?.loading === true,
              onInvoke: () => void actions.introspectOrcStream(page.stripe, page.stream),
            }
          : undefined}
      >
        <OrcStructureView
          hostClaims={memberClaims}
          data={orcData}
          actions={actions}
          route={page}
          scrollTop={tableScroll}
          onScrollTopChange={rememberTableScroll}
          streamIntrospectAvailable={formatActionIsPresented(streamIntrospect)}
          onOpenSchema={() => onNavigate(memberRoute({
            within: null,
            physical: { kind: "orcFile", page: { page: "schema" } },
          }))}
          onOpenStripes={() => onNavigate(memberRoute({
            within: null,
            physical: { kind: "orcFile", page: { page: "stripes" } },
          }))}
          onOpenStoredPayload={page.page === "stream"
            ? () => onNavigate(memberRoute({
                within: null,
                physical: {
                  kind: "orcFile",
                  page: {
                    page: "stream-stored-payload",
                    stripe: page.stripe,
                    stream: page.stream,
                  },
                },
              }))
            : undefined}
        />
      </FormatRouteFrame>
    );
  }
  if (route.physical?.kind === "avroFile") {
    const page = route.physical.page;
    const nested = data.nestedAvro;
    if (!nested) {
      return (
        <IcebergFileIdentityPage data={data} route={route}>
          <MemberStructurePendingCard ui={session.ui} t={t} />
        </IcebergFileIdentityPage>
      );
    }
    const avroData: AvroInspectorData & { fileEvidence: AvroFileEvidence | null } = {
      targetKind: "avroFile",
      overview: null,
      quickLook: data.quickLook,
      ...nested,
      query: data.query,
    };
    if (page.page === "block-stored-payload") {
      return <AvroStoredPayloadView data={avroData} block={page.block} />;
    }
    return (
      <FormatRouteFrame
        scope={{ kind: "file" }}
        ui={session.ui}
        actions={actions}
        previewAdmission={previewAdmission}
      >
        <AvroStructureView
          hostClaims={memberClaims}
          data={avroData}
          actions={actions}
          route={page}
          scrollTop={tableScroll}
          onScrollTopChange={rememberTableScroll}
          blockDetailAvailable={formatActionIsPresented(blockDetail)}
          onOpenSchema={() => onNavigate(memberRoute({
            within: null,
            physical: { kind: "avroFile", page: { page: "schema" } },
          }))}
          onOpenBlocks={() => onNavigate(memberRoute({
            within: null,
            physical: { kind: "avroFile", page: { page: "blocks" } },
          }))}
          onOpenStoredPayload={page.page === "block"
            ? () => onNavigate(memberRoute({
                within: null,
                physical: {
                  kind: "avroFile",
                  page: { page: "block-stored-payload", block: page.block },
                },
              }))
            : undefined}
          onSchemaPageChange={actions.loadAvroSchemaPage}
          onBlockPageChange={actions.loadAvroBlockPage}
        />
      </FormatRouteFrame>
    );
  }
  const page = route.within;
  if (!page || !data.nested) {
    return <IcebergFileIdentityPage data={data} route={route} />;
  }
  const nested: ParquetInspectorData = {
    targetKind: "parquetFile",
    overview: null,
    quickLook: data.quickLook,
    ...data.nested,
    preview: data.preview,
    pageDetail: data.pageDetail,
    query: data.query,
  };
  const subjectKey = addressedParquetSubjectKey({
    root: "file",
    file: icebergRoute(route),
  });
  if (!subjectKey) {
    return (
      <IcebergFileIdentityPage data={data} route={route}>
        <MemberStructurePendingCard ui={session.ui} t={t} />
      </IcebergFileIdentityPage>
    );
  }
  const previewScope = page.page === "page-stored-payload"
    ? null
    : parquetFilePreviewScope(page);
  const content = (
    <ParquetStructureView
      hostClaims={memberClaims}
      data={nested}
      route={page}
      actions={actions}
      ownerKey={session.tab.tabId}
      subjectKey={subjectKey}
      fileReference={route.fileRef ?? undefined}
      quickLookExpanded={session.ui.quickLookExpanded}
      quickLookHover={session.ui.quickLookHover}
      onOpenQuickLookIdentity={(identity) => {
        const level = parquetQuickLookRoute(identity);
        if (level) onNavigate(memberRoute({ within: level, physical: null }));
      }}
      reads={parquetArenaReads(session.ui, actions, page)}
      scrollTop={tableScroll}
      onScrollTopChange={rememberTableScroll}
      onOpenSchema={() => onNavigate(memberRoute({
        within: { page: "schema" },
        physical: null,
      }))}
      onOpenRowGroups={() => onNavigate(memberRoute({
        within: { page: "row-groups" },
        physical: null,
      }))}
      onOpenSchemaField={(fieldId) => onNavigate(memberRoute({
        within: { page: "schema-field", fieldId },
        physical: null,
      }))}
      onOpenStoredPayload={page.page === "page"
        ? () => onNavigate(routeToParquetLevel({
            root: "file",
            file: icebergRoute(route),
          }, {
            page: "page-stored-payload",
            rowGroup: page.rowGroup,
            column: page.column,
            parquetPage: page.parquetPage,
          }))
        : undefined}
    />
  );
  return previewScope ? (
    <FormatRouteFrame
      scope={previewScope}
      ui={session.ui}
      actions={actions}
      previewAdmission={previewAdmission}
      introspect={page.page === "page"
        ? {
            admission: projectPageIntrospect(formatCapabilities, route),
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
      {content}
    </FormatRouteFrame>
  ) : content;
}
