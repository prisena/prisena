import type { LegacyFormatFrontendModule, LegacyFormatSessionDataProjectionInput } from "./legacySessionIO";
import { createElement } from "react";
import type {
  AvroFileRoute,
  AvroInspectorData,
  FileOverview,
  FileRoute,
  InspectionRoute,
  InspectionSessionBinding,
  InspectorData,
  SectionKey,
} from "../../types";
import { inspectorApi } from "../../api";
import { dispatchFormatOperation } from "../../api/formatOperation";
import { AvroFileRouteView } from "../../components/avro/AvroFileRouteView";
import {
  avroQuickLookOutlineIds,
  avroQuickLookSubject,
} from "../../components/avro/quickLookAvro";
import { drawnQuickLookAccount } from "../../components/quicklook/drawnQuickLookAccount";
import { avroRoute } from "../../workbench/inspectionRoute";
import type { InspectionSessionState } from "../../workbench/workspaceState";
import { projectAvroNavigation } from "./avroNavigation";
import { projectAvroBreadcrumbs } from "./avroBreadcrumbs";
import {
  avroOutlineAncestorIds,
  avroOutlineLoadIsAvailable,
  avroOutlineRouteAllowsExpansion,
  projectAvroOutline,
} from "./avroOutline";
import { createAvroSessionIO } from "./avroSessionIO";
import {
  FormatFrontendError,
  freezeRouteProjection,
  notApplicableFormatNativeAction,
  projectFormatNativeAction,
  projectedFunction,
  type AvroFunctionId,
  type FormatCapabilities,
  type FormatFilePresentationInput,
  type FormatFrontendModule,
  type FormatNativeActionProjection,
  type FormatPreviewReadInput,
  type FormatSessionActionBindingInput,
  type Translate,
} from "./types";

export const AVRO_FUNCTION_IDS = Object.freeze([
  "avro.recognize",
  "avro.open",
  "avro.header",
  "avro.schema",
  "avro.blocks",
  "avro.quick-look",
  "avro.preview",
  "avro.block-detail",
  "avro.query",
  "avro.generate",
] satisfies readonly AvroFunctionId[]);

const NO_AVRO_QUICK_LOOK_OUTLINE_IDS: ReadonlyMap<string, string> = new Map();

/** The one Function that owns each standalone Avro Route. */
export function avroRouteFunction(route: AvroFileRoute): AvroFunctionId {
  switch (route.page) {
    case "overview": return "avro.open";
    case "header": return "avro.header";
    case "schema": return "avro.schema";
    case "blocks":
    case "block": return "avro.blocks";
    case "block-stored-payload": return "avro.block-detail";
  }
}

/** Explicit Block Detail for a standalone Avro Session. */
export function projectAvroBlockDetail(
  capabilities: FormatCapabilities,
  route: AvroFileRoute,
): FormatNativeActionProjection<"blockDetail"> {
  if (route.page !== "block") {
    return notApplicableFormatNativeAction("avroFile", "blockDetail");
  }
  return projectFormatNativeAction(capabilities, "avroFile", "blockDetail", "avro.block-detail");
}

export function projectAvroPreview(
  capabilities: FormatCapabilities,
  _route: AvroFileRoute,
): FormatNativeActionProjection<"preview"> {
  return projectFormatNativeAction(capabilities, "avroFile", "preview", "avro.preview");
}

export function projectAvroQuickLook(
  capabilities: FormatCapabilities,
  _route: AvroFileRoute,
): FormatNativeActionProjection<"quickLook"> {
  return projectFormatNativeAction(capabilities, "avroFile", "quickLook", "avro.quick-look");
}

export const avroFrontendModule: LegacyFormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "avroFile",
    formatId: "avro",
    functionIds: AVRO_FUNCTION_IDS,
    queryFunctionId: "avro.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "avroFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Avro frontend cannot project another format's File Route",
      );
    }
    return freezeRouteProjection(
      "avroFile",
      projectedFunction(capabilities, avroRouteFunction(route.page)),
    );
  },
  renderFile(input: FormatFilePresentationInput) {
    if (
      input.route.kind !== "avroFile"
      || input.session.data.targetKind !== "avroFile"
      || input.session.actions.targetKind !== "avroFile"
    ) {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Avro presentation cannot render another format's File Route",
      );
    }
    return createElement(AvroFileRouteView, {
      ui: input.session.ui,
      data: input.session.data,
      actions: input.session.actions,
      page: input.route.page,
      formatCapabilities: input.capabilities,
      tableScroll: input.tableScroll,
      rememberTableScroll: input.rememberTableScroll,
      onNavigate: input.onNavigate,
      projectPreview: projectAvroPreview,
      projectQuickLook: projectAvroQuickLook,
      projectBlockDetail: projectAvroBlockDetail,
    });
  },
  projectLegacyData(input: LegacyFormatSessionDataProjectionInput): AvroInspectorData {
    if (input.overview.targetKind !== "avroFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Avro data projection cannot own another target kind",
      );
    }
    return {
      targetKind: "avroFile",
      overview: input.overview,
      quickLook: input.quickLook,
      header: input.metadata.avroHeader,
      schema: input.metadata.avroSchema,
      blocks: input.metadata.avroBlocks,
      blockDetails: input.metadata.avroBlockDetails,
      blockDetail: input.metadata.avroBlockDetail,
      preview: input.preview,
      pageDetail: null,
      query: input.query,
    };
  },
  projectPreview(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "avroFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Avro Preview cannot project another format's File Route",
      );
    }
    return projectAvroPreview(capabilities, route.page);
  },
  readPreview(input: FormatPreviewReadInput) {
    if (input.route.kind !== "avroFile" || input.scope.kind !== "file") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Avro Preview can read only its standalone file scope",
      );
    }
    return inspectorApi.previewAvroData(input.sessionId, input.offset, input.limit);
  },
  projectQuickLook(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "avroFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Avro Quick Look cannot project another format's File Route",
      );
    }
    const subject = avroQuickLookSubject(route.page);
    return Object.freeze({
      action: projectAvroQuickLook(capabilities, route.page),
      request: subject === null
        ? null
        : Object.freeze({ subject, detail: "folded" as const }),
    });
  },
  projectBlockDetail(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "avroFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Avro Block Detail cannot project another format's File Route",
      );
    }
    const page = route.page.page === "block-stored-payload"
      ? { page: "block" as const, block: route.page.block }
      : route.page;
    return projectAvroBlockDetail(capabilities, page);
  },
  createSessionIO: createAvroSessionIO,
  bindActions(input: FormatSessionActionBindingInput) {
    if (input.targetKind !== "avroFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Avro actions cannot bind another target kind",
      );
    }
    return Object.freeze({
      ...input.sharedActions,
      ...input.avroLevelActions,
      targetKind: "avroFile" as const,
    });
  },
  routeLabel(route: FileRoute, t: Translate) {
    if (route.kind !== "avroFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Avro route label cannot name another format's File Route",
      );
    }
    switch (route.page.page) {
      case "overview": return t("nav.overview");
      case "header": return t("avro.header");
      case "schema": return t("nav.schema");
      case "blocks": return t("avro.dataBlocks");
      case "block": return t("avro.blockLabel", { block: route.page.block });
      case "block-stored-payload": return t("pages.byteViewerStoredLayer");
    }
  },
  defaultQuery(overview: FileOverview) {
    if (overview.targetKind !== "avroFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Avro Query draft cannot use another target's overview",
      );
    }
    return "SELECT\n  *\nFROM data";
  },
  projectLegacySectionRoute(
    session: InspectionSessionState,
    _route: InspectionRoute,
    section: SectionKey,
  ): InspectionRoute {
    if (session.overview.targetKind !== "avroFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Avro Section navigation cannot use another target kind",
      );
    }
    const page = section === "schema"
      ? { page: "schema" as const }
      : section === "row-groups" || section === "columns"
        ? { page: "blocks" as const }
        : { page: "overview" as const };
    return { root: "file", file: avroRoute(page) };
  },
  queryCompletionFields(data: InspectorData): readonly string[] {
    if (data.targetKind !== "avroFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Avro SQL completion cannot use another target kind",
      );
    }
    return [];
  },
  projectQuickLookOutlineIds(
    session: InspectionSessionBinding,
  ): ReadonlyMap<string, string> {
    if (session.data.targetKind !== "avroFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Avro Quick Look Outline cannot use another target kind",
      );
    }
    if (session.route.root !== "file" || session.route.file.kind !== "avroFile") {
      return NO_AVRO_QUICK_LOOK_OUTLINE_IDS;
    }
    const subject = avroQuickLookSubject(session.route.file.page);
    const account = subject === null
      ? null
      : drawnQuickLookAccount(session, subject);
    return account === null
      ? NO_AVRO_QUICK_LOOK_OUTLINE_IDS
      : avroQuickLookOutlineIds(account);
  },
  projectNavigation: projectAvroNavigation,
  projectOutline: projectAvroOutline,
  outlineAncestorIds: avroOutlineAncestorIds,
  outlineLoadIsAvailable: avroOutlineLoadIsAvailable,
  outlineRouteAllowsExpansion: avroOutlineRouteAllowsExpansion,
  projectBreadcrumbs: projectAvroBreadcrumbs,
});
