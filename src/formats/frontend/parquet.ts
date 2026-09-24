import { createElement } from "react";
import { ParquetFileRouteView } from "../../components/parquet/ParquetFileRouteView";
import { parquetQuickLookSubject } from "../../components/parquet/quickLookParquet";
import { sqlCompletionFields } from "../../components/sql-editor/SqlEditor";
import { defaultQueryForSchema } from "../../queryDraftBase";
import type {
  FileOverview,
  FileRoute,
  InspectorData,
  InspectionRoute,
  ParquetFileRoute,
  ParquetInspectorData,
  SectionKey,
} from "../../types";
import { addressedParquetPage, parquetRoute } from "../../workbench/inspectionRoute";
import {
  projectParquetPageIntrospect,
  projectParquetPreview,
  projectParquetQuickLook,
} from "./parquetActions";
import { parquetLevelRouteLabel, projectParquetBreadcrumbs } from "./parquetBreadcrumbs";
import { reduceParquetPageDetail } from "./parquetPageDetailState";
import { reduceParquetPreview, type ParquetPreviewAction } from "./parquetPreviewState";
import {
  createParquetFileState,
  readParquetFileState,
  transitionParquetQuickLookUi,
  withParquetPageDetail,
  withParquetPreview,
  type ParquetQuickLookUiAction,
} from "./parquetFileState";
import { projectParquetNavigation } from "./parquetNavigation";
import {
  parquetOutlineAncestorIds,
  parquetOutlineLoadIsAvailable,
  parquetOutlineRouteAllowsExpansion,
  projectParquetOutline,
} from "./parquetOutline";
import { createParquetSessionIO } from "./parquetSessionIO";
import {
  createParquetSessionState,
  discardPendingParquetSession,
  navigateParquetStructure,
  readParquetSessionState,
  transitionParquetColumns,
  transitionParquetPages,
  transitionParquetStructure,
  transitionParquetQuickLook,
  withParquetRowGroupWindow,
} from "./parquetSessionState";
import {
  FormatFrontendError,
  freezeRouteProjection,
  projectedFunction,
  type FormatCapabilities,
  type FormatFilePresentationInput,
  type FormatFrontendModule,
  type FormatScopedPreviewReadInput,
  type FormatSessionActionBindingInput,
  type FormatSessionDataProjectionInput,
  type FormatStructureTransitionContext,
  type ParquetFunctionId,
  type Translate,
} from "./types";

export {
  projectParquetPageIntrospect,
  projectParquetPreview,
  projectParquetQuickLook
} from "./parquetActions";

type ParquetSectionSession = Parameters<NonNullable<FormatFrontendModule["projectSectionRoute"]>>[0];

export const PARQUET_FUNCTION_IDS = Object.freeze([
  "parquet.recognize",
  "parquet.open",
  "parquet.schema",
  "parquet.row-groups",
  "parquet.column-chunks",
  "parquet.pages",
  "parquet.quick-look",
  "parquet.preview",
  "parquet.page-introspect",
  "parquet.query",
  "parquet.generate",
] satisfies readonly ParquetFunctionId[]);

function requiredFunction(route: ParquetFileRoute): ParquetFunctionId {
  switch (route.page) {
    case "overview": return "parquet.open";
    case "schema":
    case "schema-field": return "parquet.schema";
    case "row-groups":
    case "row-group": return "parquet.row-groups";
    case "column-chunk": return "parquet.column-chunks";
    case "page": return "parquet.pages";
    case "page-stored-payload": return "parquet.page-introspect";
  }
}

function defaultParquetPage(route: FileRoute): ParquetFileRoute {
  if (route.kind !== "parquetFile" || route.page.page === "plugin") {
    throw new FormatFrontendError(
      "routeTargetMismatch",
      "The default Parquet frontend cannot claim another plugin's private File page",
    );
  }
  return route.page;
}

export const parquetFrontendModule: FormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "parquetFile",
    formatId: "parquet",
    functionIds: PARQUET_FUNCTION_IDS,
    queryFunctionId: "parquet.query",
  }),
  sessionState: Object.freeze({
    create: createParquetSessionState,
    readQuickLook: (value: unknown) => readParquetSessionState(value).quickLook,
    transitionQuickLook: (value: unknown, action: unknown, closing: boolean) =>
      transitionParquetQuickLook(
        readParquetSessionState(value),
        action as Parameters<typeof transitionParquetQuickLook>[1],
        closing,
      ),
    discardPending: (value: unknown) =>
      discardPendingParquetSession(readParquetSessionState(value)),
    navigateStructure: (value: unknown, route: InspectionRoute) =>
      navigateParquetStructure(readParquetSessionState(value), route),
    readStructuralPending: (value: unknown) => {
      const state = readParquetSessionState(value);
      return {
        pendingMetadata: state.pendingMetadata,
        pendingOutlineColumn: state.pendingOutlineColumn,
        pendingOutlinePage: state.pendingOutlinePage,
      };
    },
    transitionStructure: (value: unknown, action: unknown, context: FormatStructureTransitionContext) =>
      transitionParquetStructure(
        readParquetSessionState(value),
        action as Parameters<typeof transitionParquetStructure>[1],
        context,
      ),
    readRowGroups: (value: unknown) => readParquetSessionState(value).rowGroupWindow,
    withRowGroups: (value: unknown, page: Parameters<typeof withParquetRowGroupWindow>[1]) =>
      withParquetRowGroupWindow(readParquetSessionState(value), page),
    readColumns: (value: unknown) => {
      const state = readParquetSessionState(value);
      return { columnPaths: state.columnPaths, columnChunks: state.columnChunks };
    },
    transitionColumns: (value: unknown, event: unknown) =>
      transitionParquetColumns(
        readParquetSessionState(value),
        event as Parameters<typeof transitionParquetColumns>[1],
      ),
    readPages: (value: unknown) => {
      const state = readParquetSessionState(value);
      return { pages: state.pages, outlinePages: state.outlinePages };
    },
    transitionPages: (value: unknown, event: unknown) =>
      transitionParquetPages(
        readParquetSessionState(value),
        event as Parameters<typeof transitionParquetPages>[1],
      ),
  }),
  fileState: Object.freeze({
    create: createParquetFileState,
    readQuickLookUi: (value: unknown) => readParquetFileState(value).quickLookUi,
    transitionQuickLookUi: (value: unknown, action: unknown) =>
      transitionParquetQuickLookUi(
        readParquetFileState(value), action as ParquetQuickLookUiAction,
      ),
    readPreview: (value: unknown) => readParquetFileState(value).preview,
    withPreview: (value: unknown, preview: Parameters<typeof withParquetPreview>[1]) =>
      withParquetPreview(readParquetFileState(value), preview),
    readPageDetail: (value: unknown) => readParquetFileState(value).pageDetail,
    withPageDetail: (value: unknown, detail: Parameters<typeof withParquetPageDetail>[1]) =>
      withParquetPageDetail(readParquetFileState(value), detail),
    transitionPageDetail: (
      value: unknown,
      route: Parameters<typeof reduceParquetPageDetail>[1],
      action: unknown,
      closing: boolean,
    ) => {
      const state = readParquetFileState(value);
      const next = reduceParquetPageDetail(
        state.pageDetail,
        route,
        action as Parameters<typeof reduceParquetPageDetail>[2],
        closing,
      );
      return withParquetPageDetail(state, next);
    },
    transitionPreview: (
      value: unknown,
      route: Parameters<typeof reduceParquetPreview>[1],
      action: unknown,
      busy: boolean,
    ) => {
      const state = readParquetFileState(value);
      const next = reduceParquetPreview(state.preview, route, action as ParquetPreviewAction, busy);
      return next === undefined ? undefined : withParquetPreview(state, next);
    },
  }),
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "parquetFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Parquet frontend cannot project another format's File Route",
      );
    }
    return freezeRouteProjection(
      "parquetFile",
      projectedFunction(capabilities, requiredFunction(defaultParquetPage(route))),
    );
  },
  renderFile(input: FormatFilePresentationInput) {
    if (
      input.route.kind !== "parquetFile"
      || input.session.data.targetKind !== "parquetFile"
      || input.session.actions.targetKind !== "parquetFile"
    ) {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Parquet presentation cannot render another format's File Route",
      );
    }
    const page = defaultParquetPage(input.route);
    return createElement(ParquetFileRouteView, {
      tabId: input.session.tab.tabId,
      ui: input.session.ui,
      data: input.session.data,
      actions: input.session.actions,
      page,
      route: { root: "file", file: input.route },
      formatCapabilities: input.capabilities,
      tableScroll: input.tableScroll,
      rememberTableScroll: input.rememberTableScroll,
      onNavigate: input.onNavigate,
      projectPreview: projectParquetPreview,
      projectQuickLook: projectParquetQuickLook,
      projectPageIntrospect: projectParquetPageIntrospect,
    });
  },
  projectData(input: FormatSessionDataProjectionInput): ParquetInspectorData {
    if (input.overview.targetKind !== "parquetFile"
      || input.overview.openEvidence === "minimum") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Parquet data projection cannot own another target kind",
      );
    }
    return {
      targetKind: "parquetFile",
      overview: input.overview,
      quickLook: input.quickLook,
      rowGroups: input.metadata.rowGroups,
      rowGroupOffset: input.metadata.rowGroupOffset,
      rowGroupLimit: input.metadata.rowGroupLimit,
      rowGroupTotal: input.metadata.rowGroupTotal,
      columnPaths: input.metadata.columnPaths,
      columnChunks: input.metadata.columnChunks,
      pages: input.metadata.pages,
      preview: input.preview,
      pageDetail: input.pageDetail,
      query: input.query,
    };
  },
  projectPreview(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "parquetFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Parquet Preview cannot project another format's File Route",
      );
    }
    return projectParquetPreview(capabilities, defaultParquetPage(route));
  },
  readScopedPreview(input: FormatScopedPreviewReadInput) {
    if (input.route.kind !== "parquetFile" || input.scope.kind === "paimon") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Parquet Preview cannot read another format's scope",
      );
    }
    return input.readRows();
  },
  projectQuickLook(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "parquetFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Parquet Quick Look cannot project another format's File Route",
      );
    }
    const page = defaultParquetPage(route);
    const subject = parquetQuickLookSubject(page);
    return Object.freeze({
      action: projectParquetQuickLook(capabilities, page),
      request: subject === null
        ? null
        : Object.freeze({ subject, detail: "folded" as const }),
    });
  },
  projectPageIntrospect(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "parquetFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Parquet Page Introspect cannot project another format's File Route",
      );
    }
    const sourcePage = defaultParquetPage(route);
    const page = sourcePage.page === "page-stored-payload"
      ? {
          page: "page" as const,
          rowGroup: sourcePage.rowGroup,
          column: sourcePage.column,
          parquetPage: sourcePage.parquetPage,
        }
      : sourcePage;
    return projectParquetPageIntrospect(capabilities, page);
  },
  createScopedSessionIO: createParquetSessionIO,
  bindActions(input: FormatSessionActionBindingInput) {
    if (input.targetKind !== "parquetFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Parquet actions cannot bind another target kind",
      );
    }
    return Object.freeze({
      ...input.sharedActions,
      ...input.parquetLevelActions,
      targetKind: "parquetFile" as const,
      pickFile: input.openTarget,
    });
  },
  routeLabel(route: FileRoute, t: Translate) {
    if (route.kind !== "parquetFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Parquet route label cannot name another format's File Route",
      );
    }
    return parquetLevelRouteLabel(defaultParquetPage(route), t);
  },
  defaultQuery(overview: FileOverview) {
    if (overview.targetKind !== "parquetFile"
      || overview.openEvidence === "minimum") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Parquet Query draft cannot use another target's overview",
      );
    }
    return defaultQueryForSchema(overview.schema);
  },
  queryCompletionFields(data: InspectorData) {
    if (data.targetKind !== "parquetFile") {
      throw new FormatFrontendError("projectionTargetMismatch", "Parquet Query completion cannot use another target");
    }
    return sqlCompletionFields(data.overview?.schema ?? []);
  },
  projectSectionRoute(session: ParquetSectionSession, route: InspectionRoute, section: SectionKey): InspectionRoute {
    if (session.overview.targetKind !== "parquetFile") {
      throw new FormatFrontendError("projectionTargetMismatch", "Parquet Section navigation cannot use another target");
    }
    switch (section) {
      case "overview":
      case "snapshot":
      case "manifests":
      case "stripes":
        return { root: "file", file: parquetRoute({ page: "overview" }) };
      case "schema":
        return { root: "file", file: parquetRoute({ page: "schema" }) };
      case "row-groups":
        return { root: "file", file: parquetRoute({ page: "row-groups" }) };
      case "columns": {
        const filePage = addressedParquetPage(route);
        const rowGroup = filePage && "rowGroup" in filePage
          ? filePage.rowGroup : session.metadata.rowGroups[0]?.ordinal ?? 0;
        return { root: "file", file: parquetRoute({ page: "row-group", rowGroup }) };
      }
      case "query": return { root: "query" };
      case "plan": return { root: "run", page: "plans" };
      case "results": return { root: "run", page: "results" };
      case "arrow": return { root: "run", page: "arrow" };
    }
  },
  projectNavigation: projectParquetNavigation,
  projectOutline: projectParquetOutline,
  outlineAncestorIds: parquetOutlineAncestorIds,
  outlineLoadIsAvailable: parquetOutlineLoadIsAvailable,
  outlineRouteAllowsExpansion: parquetOutlineRouteAllowsExpansion,
  projectBreadcrumbs: projectParquetBreadcrumbs,
});
