import type {
  AvroFileRoute,
  AvroInspectorActions,
  AvroInspectorData,
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import { useI18n } from "../../i18n";
import { avroRoute } from "../../workbench/inspectionRoute";
import {
  formatFileRouteIsRequestable,
  type FormatCapabilities,
  type FormatNativeActionProjection,
} from "../../formats/frontend/types";
import type { AccountRead } from "../primitives/accountEvidence";
import { useQuickLookPicture } from "../quicklook/useQuickLookPicture";
import {
  AvroStoredPayloadView,
  AvroStructureView,
} from "./AvroStructureViews";
import {
  avroIdentityLabel,
  avroQuickLookRoute,
  avroQuickLookSubject,
} from "./quickLookAvro";
import {
  FormatRouteFrame,
  formatActionIsPresented,
} from "../workbench/FormatRouteFrame";

export interface AvroFileRouteViewProps {
  ui: InspectionSessionBinding["ui"];
  data: AvroInspectorData;
  actions: AvroInspectorActions;
  page: AvroFileRoute;
  formatCapabilities: FormatCapabilities;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  onNavigate(route: InspectionRoute): void;
  projectPreview(
    capabilities: FormatCapabilities,
    route: AvroFileRoute,
  ): FormatNativeActionProjection<"preview">;
  projectQuickLook(
    capabilities: FormatCapabilities,
    route: AvroFileRoute,
  ): FormatNativeActionProjection<"quickLook">;
  projectBlockDetail(
    capabilities: FormatCapabilities,
    route: AvroFileRoute,
  ): FormatNativeActionProjection<"blockDetail">;
}

/** Complete standalone Avro File-route presentation owned by its module. */
export function AvroFileRouteView({
  ui,
  data,
  actions,
  page,
  formatCapabilities,
  tableScroll,
  rememberTableScroll,
  onNavigate,
  projectPreview,
  projectQuickLook,
  projectBlockDetail,
}: AvroFileRouteViewProps) {
  const { formats, t } = useI18n();
  const quickLookAvailable = formatActionIsPresented(projectQuickLook(
    formatCapabilities,
    page,
  ));
  const blockDetailAvailable = formatActionIsPresented(projectBlockDetail(
    formatCapabilities,
    page,
  ));
  const picture = useQuickLookPicture({
    subject: quickLookAvailable ? avroQuickLookSubject(page) : null,
    quickLook: data.quickLook,
    actions,
    expanded: ui.quickLookExpanded,
    hoverKey: ui.quickLookHover,
    onDrill: (identity) => {
      const level = avroQuickLookRoute(identity);
      if (level && canOpenRoute(formatCapabilities, level)) {
        onNavigate({ root: "file", file: avroRoute(level) });
      }
    },
    identityLabel: (identity) => avroIdentityLabel(identity, t, formats),
  });
  if (page.page === "block-stored-payload") {
    return <AvroStoredPayloadView data={data} block={page.block} />;
  }
  const schemaAvailable = canOpenRoute(formatCapabilities, { page: "schema" });
  const blocksAvailable = canOpenRoute(formatCapabilities, { page: "blocks" });
  return (
    <FormatRouteFrame
      scope={{ kind: "file" }}
      ui={ui}
      actions={actions}
      previewAdmission={projectPreview(formatCapabilities, page)}
    >
      <AvroStructureView
        data={data}
        read={sessionStructureRead(ui)}
        actions={actions}
        route={page}
        picture={picture}
        scrollTop={tableScroll}
        onScrollTopChange={rememberTableScroll}
        blockDetailAvailable={blockDetailAvailable}
        onOpenSchema={schemaAvailable ? () => onNavigate({
          root: "file",
          file: avroRoute({ page: "schema" }),
        }) : undefined}
        onOpenBlocks={blocksAvailable ? () => onNavigate({
          root: "file",
          file: avroRoute({ page: "blocks" }),
        }) : undefined}
        onOpenStoredPayload={page.page === "block" && blockDetailAvailable
          ? () => onNavigate({
              root: "file",
              file: avroRoute({ page: "block-stored-payload", block: page.block }),
            })
          : undefined}
        onSchemaPageChange={actions.loadAvroSchemaPage}
        onBlockPageChange={actions.loadAvroBlockPage}
      />
    </FormatRouteFrame>
  );
}

function canOpenRoute(
  capabilities: FormatCapabilities,
  page: AvroFileRoute,
): boolean {
  return formatFileRouteIsRequestable(capabilities, avroRoute(page));
}

function sessionStructureRead(ui: InspectionSessionBinding["ui"]): AccountRead {
  if (
    ui.busy === "row-groups"
    || ui.busy === "columns"
    || ui.busy === "pages"
    || ui.busy === "manifests"
  ) return { kind: "reading" };
  if (ui.error && ui.errorCategory === "metadata") {
    return { kind: "failed", error: ui.error };
  }
  return { kind: "settled" };
}
