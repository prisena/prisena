import { createElement } from "react";
import type {
  OrcFileRoute,
  OrcInspectorData,
} from "../../types";
import { dispatchFormatOperation } from "../../api/formatOperation";
import { OrcFileRouteView } from "../../components/orc/OrcFileRouteView";
import { projectOrcNavigation } from "./orcNavigation";
import { projectOrcBreadcrumbs } from "./orcBreadcrumbs";
import {
  orcOutlineAncestorIds,
  orcOutlineLoadIsAvailable,
  orcOutlineRouteAllowsExpansion,
  projectOrcOutline,
} from "./orcOutline";
import {
  FormatFrontendError,
  freezeRouteProjection,
  notApplicableFormatNativeAction,
  projectFormatNativeAction,
  projectedFunction,
  type FormatCapabilities,
  type FormatFrontendModule,
  type FormatFilePresentationInput,
  type FormatNativeActionProjection,
  type FormatSessionDataProjectionInput,
  type OrcFunctionId,
} from "./types";

export const ORC_FUNCTION_IDS = Object.freeze([
  "orc.recognize",
  "orc.open",
  "orc.schema",
  "orc.stripes",
  "orc.streams",
  "orc.quick-look",
  "orc.preview",
  "orc.stream-introspect",
  "orc.query",
] satisfies readonly OrcFunctionId[]);

/** The one Function that owns each standalone ORC Route. */
export function orcRouteFunction(route: OrcFileRoute): OrcFunctionId {
  switch (route.page) {
    case "overview": return "orc.open";
    case "schema": return "orc.schema";
    case "stripes":
    case "stripe": return "orc.stripes";
    case "stripe-streams":
    case "column":
    case "stream": return "orc.streams";
    case "stream-entries":
    case "stream-stored-payload": return "orc.stream-introspect";
  }
}

/** Explicit Stream Introspect for a standalone ORC Session. */
export function projectOrcStreamIntrospect(
  capabilities: FormatCapabilities,
  route: OrcFileRoute,
): FormatNativeActionProjection<"streamIntrospect"> {
  if (route.page !== "stream") {
    return notApplicableFormatNativeAction("orcFile", "streamIntrospect");
  }
  return projectFormatNativeAction(
    capabilities,
    "orcFile",
    "streamIntrospect",
    "orc.stream-introspect",
  );
}

export function projectOrcPreview(
  capabilities: FormatCapabilities,
  _route: OrcFileRoute,
): FormatNativeActionProjection<"preview"> {
  return projectFormatNativeAction(capabilities, "orcFile", "preview", "orc.preview");
}

export function projectOrcQuickLook(
  capabilities: FormatCapabilities,
  _route: OrcFileRoute,
): FormatNativeActionProjection<"quickLook"> {
  return projectFormatNativeAction(capabilities, "orcFile", "quickLook", "orc.quick-look");
}

export const orcFrontendModule: FormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "orcFile",
    formatId: "orc",
    functionIds: ORC_FUNCTION_IDS,
    queryFunctionId: "orc.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "orcFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "ORC frontend cannot project another format's File Route",
      );
    }
    return freezeRouteProjection(
      "orcFile",
      projectedFunction(capabilities, orcRouteFunction(route.page)),
    );
  },
  renderFile(input: FormatFilePresentationInput) {
    if (
      input.route.kind !== "orcFile"
      || input.session.data.targetKind !== "orcFile"
      || input.session.actions.targetKind !== "orcFile"
    ) {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "ORC presentation cannot render another format's File Route",
      );
    }
    return createElement(OrcFileRouteView, {
      ui: input.session.ui,
      data: input.session.data,
      actions: input.session.actions,
      page: input.route.page,
      formatCapabilities: input.capabilities,
      tableScroll: input.tableScroll,
      rememberTableScroll: input.rememberTableScroll,
      onNavigate: input.onNavigate,
      projectPreview: projectOrcPreview,
      projectQuickLook: projectOrcQuickLook,
      projectStreamIntrospect: projectOrcStreamIntrospect,
    });
  },
  projectData(input: FormatSessionDataProjectionInput): OrcInspectorData {
    if (input.overview.targetKind !== "orcFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "ORC data projection cannot own another target kind",
      );
    }
    return {
      targetKind: "orcFile",
      overview: input.overview,
      quickLook: input.quickLook,
      schema: input.metadata.orcSchema,
      stripes: input.metadata.orcStripes,
      columns: input.metadata.orcColumns,
      streams: input.metadata.orcStreams,
      streamDetails: input.metadata.orcStreamDetails,
      streamDetail: input.metadata.orcStreamDetail,
      preview: input.preview,
      pageDetail: null,
      query: input.query,
    };
  },
  projectNavigation: projectOrcNavigation,
  projectOutline: projectOrcOutline,
  outlineAncestorIds: orcOutlineAncestorIds,
  outlineLoadIsAvailable: orcOutlineLoadIsAvailable,
  outlineRouteAllowsExpansion: orcOutlineRouteAllowsExpansion,
  projectBreadcrumbs: projectOrcBreadcrumbs,
});
