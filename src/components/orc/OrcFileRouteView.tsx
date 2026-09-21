import type {
  InspectionRoute,
  InspectionSessionBinding,
  OrcFileRoute,
  OrcInspectorActions,
  OrcInspectorData,
} from "../../types";
import { useI18n } from "../../i18n";
import { orcRoute } from "../../workbench/inspectionRoute";
import {
  formatFileRouteIsRequestable,
  type FormatCapabilities,
  type FormatNativeActionProjection,
} from "../../formats/frontend/types";
import type { AccountRead } from "../primitives/accountEvidence";
import { useQuickLookPicture } from "../quicklook/useQuickLookPicture";
import {
  OrcStoredPayloadView,
  OrcStructureView,
} from "./OrcStructureViews";
import {
  orcIdentityLabel,
  orcQuickLookRoute,
  orcQuickLookSubject,
} from "./quickLookOrc";
import {
  FormatRouteFrame,
  formatActionIsPresented,
} from "../workbench/FormatRouteFrame";

export interface OrcFileRouteViewProps {
  ui: InspectionSessionBinding["ui"];
  data: OrcInspectorData;
  actions: OrcInspectorActions;
  page: OrcFileRoute;
  formatCapabilities: FormatCapabilities;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  onNavigate(route: InspectionRoute): void;
  projectPreview(
    capabilities: FormatCapabilities,
    route: OrcFileRoute,
  ): FormatNativeActionProjection<"preview">;
  projectQuickLook(
    capabilities: FormatCapabilities,
    route: OrcFileRoute,
  ): FormatNativeActionProjection<"quickLook">;
  projectStreamIntrospect(
    capabilities: FormatCapabilities,
    route: OrcFileRoute,
  ): FormatNativeActionProjection<"streamIntrospect">;
}

/** Complete standalone ORC File-route presentation owned by its module. */
export function OrcFileRouteView({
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
  projectStreamIntrospect,
}: OrcFileRouteViewProps) {
  const { formats, t } = useI18n();
  const quickLookAvailable = formatActionIsPresented(projectQuickLook(
    formatCapabilities,
    page,
  ));
  const streamIntrospectAvailable = formatActionIsPresented(projectStreamIntrospect(
    formatCapabilities,
    page,
  ));
  // The stored-payload Route returns early, so build the optional picture before
  // the branch to keep hook ordering stable across navigation.
  const picture = useQuickLookPicture({
    subject: quickLookAvailable ? orcQuickLookSubject(page) : null,
    quickLook: data.quickLook,
    actions,
    expanded: ui.quickLookExpanded,
    hoverKey: ui.quickLookHover,
    onDrill: (identity) => {
      const level = orcQuickLookRoute(identity);
      if (level && canOpenRoute(formatCapabilities, level)) {
        onNavigate({ root: "file", file: orcRoute(level) });
      }
    },
    identityLabel: (identity) => orcIdentityLabel(identity, t, formats),
  });
  if (page.page === "stream-stored-payload") {
    return <OrcStoredPayloadView data={data} stripe={page.stripe} stream={page.stream} />;
  }
  const schemaAvailable = canOpenRoute(formatCapabilities, { page: "schema" });
  const stripesAvailable = canOpenRoute(formatCapabilities, { page: "stripes" });
  return (
    <FormatRouteFrame
      scope={{ kind: "file" }}
      ui={ui}
      actions={actions}
      previewAdmission={projectPreview(formatCapabilities, page)}
    >
      <OrcStructureView
        data={data}
        read={sessionStructureRead(ui)}
        actions={actions}
        route={page}
        picture={picture}
        scrollTop={tableScroll}
        onScrollTopChange={rememberTableScroll}
        streamIntrospectAvailable={streamIntrospectAvailable}
        onOpenSchema={schemaAvailable ? () => onNavigate({
          root: "file",
          file: orcRoute({ page: "schema" }),
        }) : undefined}
        onOpenStripes={stripesAvailable ? () => onNavigate({
          root: "file",
          file: orcRoute({ page: "stripes" }),
        }) : undefined}
        onOpenStoredPayload={page.page === "stream"
          ? () => onNavigate({
              root: "file",
              file: orcRoute({
                page: "stream-stored-payload",
                stripe: page.stripe,
                stream: page.stream,
              }),
            })
          : undefined}
        onOpenStripeStreams={page.page === "stripe"
          ? () => onNavigate({
              root: "file",
              file: orcRoute({ page: "stripe-streams", stripe: page.stripe }),
            })
          : undefined}
        onOpenStreamEntries={page.page === "stream"
          ? (family) => onNavigate({
              root: "file",
              file: orcRoute({
                page: "stream-entries",
                stripe: page.stripe,
                stream: page.stream,
                family,
              }),
            })
          : undefined}
      />
    </FormatRouteFrame>
  );
}

function canOpenRoute(
  capabilities: FormatCapabilities,
  page: OrcFileRoute,
): boolean {
  return formatFileRouteIsRequestable(capabilities, orcRoute(page));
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
