import type { LegacyFormatFrontendModule, LegacyFormatSessionDataProjectionInput } from "./legacySessionIO";
import { createElement } from "react";
import type {
  FileOverview,
  FileRoute,
  OrcFileRoute,
  OrcInspectorData,
} from "../../types";
import { inspectorApi } from "../../api";
import { dispatchFormatOperation } from "../../api/formatOperation";
import { OrcFileRouteView } from "../../components/orc/OrcFileRouteView";
import { orcQuickLookSubject } from "../../components/orc/quickLookOrc";
import { projectOrcNavigation } from "./orcNavigation";
import { projectOrcBreadcrumbs } from "./orcBreadcrumbs";
import {
  orcOutlineAncestorIds,
  orcOutlineLoadIsAvailable,
  orcOutlineRouteAllowsExpansion,
  projectOrcOutline,
} from "./orcOutline";
import { createOrcSessionIO } from "./orcSessionIO";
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
  type FormatPreviewReadInput,
  type FormatSessionActionBindingInput,
  type OrcFunctionId,
  type Translate,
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

export const orcFrontendModule: LegacyFormatFrontendModule = Object.freeze({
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
  projectLegacyData(input: LegacyFormatSessionDataProjectionInput): OrcInspectorData {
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
  projectPreview(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "orcFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "ORC Preview cannot project another format's File Route",
      );
    }
    return projectOrcPreview(capabilities, route.page);
  },
  readPreview(input: FormatPreviewReadInput) {
    if (input.route.kind !== "orcFile" || input.scope.kind !== "file") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "ORC Preview can read only its standalone file scope",
      );
    }
    return inspectorApi.previewOrcData(input.sessionId, input.offset, input.limit);
  },
  projectQuickLook(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "orcFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "ORC Quick Look cannot project another format's File Route",
      );
    }
    const subject = orcQuickLookSubject(route.page);
    return Object.freeze({
      action: projectOrcQuickLook(capabilities, route.page),
      request: subject === null
        ? null
        : Object.freeze({ subject, detail: "folded" as const }),
    });
  },
  projectStreamIntrospect(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "orcFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "ORC Stream Introspect cannot project another format's File Route",
      );
    }
    const page = route.page.page === "stream-entries"
      || route.page.page === "stream-stored-payload"
      ? {
          page: "stream" as const,
          stripe: route.page.stripe,
          stream: route.page.stream,
        }
      : route.page;
    return projectOrcStreamIntrospect(capabilities, page);
  },
  createSessionIO: createOrcSessionIO,
  bindActions(input: FormatSessionActionBindingInput) {
    if (input.targetKind !== "orcFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "ORC actions cannot bind another target kind",
      );
    }
    return Object.freeze({
      ...input.sharedActions,
      ...input.orcLevelActions,
      targetKind: "orcFile" as const,
    });
  },
  routeLabel(route: FileRoute, t: Translate) {
    if (route.kind !== "orcFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "ORC route label cannot name another format's File Route",
      );
    }
    switch (route.page.page) {
      case "overview": return t("nav.overview");
      case "schema": return t("nav.schema");
      case "stripes": return t("orc.stripes");
      case "stripe": return t("orc.stripeLabel", { stripe: route.page.stripe });
      case "column": return t("orc.columnLabel", { column: route.page.column });
      case "stream": return t("orc.streamLabel", { stream: route.page.stream });
      case "stripe-streams": return t("orc.streamsTitle");
      case "stream-entries": return t(route.page.family === "rowIndex"
        ? "orc.rowIndexEntries"
        : "orc.bloomEntries");
      case "stream-stored-payload": return t("pages.byteViewerStoredLayer");
    }
  },
  defaultQuery(overview: FileOverview) {
    if (overview.targetKind !== "orcFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "ORC Query draft cannot use another target's overview",
      );
    }
    return "SELECT\n  *\nFROM data";
  },
  projectNavigation: projectOrcNavigation,
  projectOutline: projectOrcOutline,
  outlineAncestorIds: orcOutlineAncestorIds,
  outlineLoadIsAvailable: orcOutlineLoadIsAvailable,
  outlineRouteAllowsExpansion: orcOutlineRouteAllowsExpansion,
  projectBreadcrumbs: projectOrcBreadcrumbs,
});
