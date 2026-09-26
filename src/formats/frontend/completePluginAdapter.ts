import type { ReactNode } from "react";
import type { ParquetPluginDeclaration, ParquetPluginCapabilities, CompiledParquetPlugin } from "./pluginCapabilities";
/** Internal registration normalization; plugins never import this module. */
import type { CompletePluginFrontend } from "./completePlugin";
import { renderCompleteFile } from "./completePlugin";
import type { FormatFilePresentationInput, FormatFrontendModule, FormatSessionStateContribution, FormatFileStateContribution } from "./types";
import { freezeRouteProjection, projectedFunction } from "./types";
import type { InspectionRoute } from "../../types";

const overviewRoute: InspectionRoute = { root: "file", file: { kind: "parquetFile", page: { page: "overview" } } };

export function bindCompleteFrontend<S, F>(definition: CompletePluginFrontend<S, F>,
  descriptor: FormatFrontendModule["descriptor"]): FormatFrontendModule {
  const nav = definition.file.navigation;
  return Object.freeze({
    descriptor,
    authoringVersion: definition.definitionVersion,
    // This is the sole heterogeneous state erasure. Workbench retains the
    // original slot values; normalization does not create another state owner.
    sessionState: definition.sessionState as FormatSessionStateContribution | undefined,
    fileState: definition.fileState as FormatFileStateContribution | undefined,
    acceptPrivateFileRoute: definition.file.acceptPrivateFileRoute,
    projectRoute: definition.file.projectRoute ?? ((route, capabilities) => {
      if (route.kind !== "parquetFile" || (route.page.page !== "overview"
        && !(route.page.page === "plugin" && definition.file.acceptPrivateFileRoute?.(route.page.key)))) {
        throw new Error("The source File contribution did not admit this route");
      }
      return freezeRouteProjection("parquetFile", projectedFunction(capabilities, "parquet.open"));
    }),
    renderFile: input => renderCompleteFile(definition, input),
    projectData: definition.metadata?.projectData ?? (input => {
      if (input.overview.targetKind !== "parquetFile" || input.overview.openEvidence !== "minimum") {
        throw new Error("A metadata-bearing Open needs its own presentation projection");
      }
      // Empty Workbench presentation, not plugin evidence or an I/O response.
      return {
        targetKind: "parquetFile", overview: null, quickLook: {}, rowGroups: [],
        rowGroupOffset: 0, rowGroupLimit: 0, rowGroupTotal: 0, columnPaths: {}, columnChunks: {},
        pages: {}, preview: null, pageDetail: null, query: null
      };
    }),
    bindActions: input => {
      if (input.targetKind !== "parquetFile") throw new Error("Plugin actions require their Parquet target");
      return Object.freeze({
        ...input.sharedActions, ...input.parquetLevelActions,
        targetKind: "parquetFile", pickFile: input.openTarget
      });
    },
    projectPreview: definition.preview?.projectPreview ?? (() => ({
      kind: "notProvided",
      targetKind: "parquetFile", action: "preview"
    })),
    readScopedPreview: definition.preview?.readScopedPreview,
    createScopedSessionIO: definition.metadata?.createScopedSessionIO,
    projectQuickLook: definition.metadata?.projectQuickLook,
    projectQuickLookOutlineIds: definition.metadata?.projectQuickLookOutlineIds,
    projectPageIntrospect: definition.metadata?.projectPageIntrospect,
    defaultQuery: definition.query?.defaultQuery,
    queryCompletionFields: definition.query?.queryCompletionFields,
    routeLabel: nav?.routeLabel ?? ((_route, t) => t("nav.overview")),
    projectSectionRoute: nav?.projectSectionRoute ?? (() => overviewRoute),
    projectNavigation: nav?.projectNavigation ?? (session => ({ id: "plugin-file", label: session.tab.sourceName, route: overviewRoute, children: [] })),
    projectOutline: nav?.projectOutline ?? (session => [{
      id: "plugin-file", label: session.tab.sourceName,
      route: overviewRoute, depth: 0, current: true, expandable: false, expanded: false
    }]),
    outlineAncestorIds: nav?.outlineAncestorIds ?? (() => []),
    outlineLoadIsAvailable: nav?.outlineLoadIsAvailable ?? (() => false),
    outlineRouteAllowsExpansion: nav?.outlineRouteAllowsExpansion ?? (() => false),
    projectBreadcrumbs: nav?.projectBreadcrumbs ?? ((_session, items) => [...items]),
  } satisfies FormatFrontendModule);
}

/** Internal mounting form, also used by named synthetic test adapters. */
export function bindCompiledPlugin(declaration: ParquetPluginDeclaration, frontend: FormatFrontendModule,
  contributions: ParquetPluginCapabilities): CompiledParquetPlugin {
  const renderFile = (input: FormatFilePresentationInput): ReactNode => {
    if (input.route.kind !== "parquetFile") {
      throw new Error("A Parquet plugin cannot render another format's File Route");
    }
    if (input.route.page.page === "plugin") {
      if (input.route.page.providerId !== declaration.providerId
        || !frontend.acceptPrivateFileRoute?.(input.route.page.key)
        || !frontend.renderFile) {
        throw new Error("The Parquet plugin did not admit this private File Route");
      }
      return frontend.renderFile(input);
    }
    const render = input.route.page.page === "overview"
      ? contributions.open.render
      : contributions.metadataPreview?.render;
    if (!render) throw new Error("The Parquet plugin has no renderer for this File Route");
    return render(input);
  };
  return Object.freeze({ declaration: Object.freeze(declaration), contributions,
    frontend: Object.freeze({ ...frontend, renderFile, pluginContributions: contributions, descriptor: Object.freeze({
      ...frontend.descriptor,
      pluginId: declaration.pluginId,
      providerId: declaration.providerId,
      functionIds: declaration.functionIds,
      capabilities: declaration.capabilities,
      legacyDefault: declaration.legacyDefault,
      queryFunctionId: declaration.capabilities.includes("query") ? "parquet.query" : undefined,
    }) }),
  });
}
