import type { ReactNode } from "react";
import type { PluginDeclaration, PluginCapabilities, CompiledPlugin } from "./pluginCapabilities";
/** Internal registration normalization; plugins never import this module. */
import type { CompletePluginFrontend } from "./completePlugin";
import { renderCompleteFile } from "./completePlugin";
import type { FormatFilePresentationInput, FormatFrontendModule, FormatSessionStateContribution, FormatFileStateContribution } from "./types";
import { FormatFrontendError, freezeRouteProjection, projectedFunction } from "./types";
import type { FormatFunctionId } from "./catalog";
import type { InspectionRoute } from "../../types";

/** A complete definition's Workbench behavior before its compiled identity is attached. */
export type CompleteFrontendBehavior = Omit<FormatFrontendModule, "descriptor" | "pluginContributions">;

/** The declaration's own `<formatId>.<name>` Function, when it declares one. */
function declaredFunction(declaration: PluginDeclaration, name: string): FormatFunctionId | undefined {
  const functionId = `${declaration.formatId}.${name}`;
  return declaration.functionIds.find((candidate) => candidate === functionId);
}

/**
 * Bind one complete definition's behavior. Every SDK default is keyed on the
 * declaration it is compiled under: its own target kind, its own Open
 * Function and its own overview route.
 */
export function bindCompleteFrontend<S, F>(
  definition: CompletePluginFrontend<S, F>,
  declaration: PluginDeclaration,
): CompleteFrontendBehavior {
  const nav = definition.file.navigation;
  const targetKind = declaration.targetKind;
  const overviewRoute: InspectionRoute = Object.freeze({
    root: "file", file: Object.freeze({ kind: targetKind, page: Object.freeze({ page: "overview" as const }) }),
  });
  return Object.freeze({
    authoringVersion: definition.definitionVersion,
    // This is the sole heterogeneous state erasure. Workbench retains the
    // original slot values; normalization does not create another state owner.
    sessionState: definition.sessionState as FormatSessionStateContribution | undefined,
    fileState: definition.fileState as FormatFileStateContribution | undefined,
    acceptPrivateFileRoute: definition.file.acceptPrivateFileRoute,
    projectRoute: definition.file.projectRoute ?? ((route, capabilities) => {
      const open = declaredFunction(declaration, "open");
      if (route.kind !== targetKind || open === undefined || (route.page.page !== "overview"
        && !(route.page.page === "plugin" && definition.file.acceptPrivateFileRoute?.(route.page.key)))) {
        throw new FormatFrontendError("routeTargetMismatch", "The source File contribution did not admit this route");
      }
      return freezeRouteProjection(targetKind, projectedFunction(capabilities, open));
    }),
    renderFile: input => renderCompleteFile(definition, input),
    projectData: definition.metadata?.projectData ?? (input => {
      if (input.overview.targetKind !== targetKind || input.overview.openEvidence !== "minimum") {
        throw new Error("A metadata-bearing Open needs its own presentation projection");
      }
      // Empty Workbench presentation, not plugin evidence or an I/O response.
      return {
        targetKind: input.overview.targetKind, overview: null, quickLook: {}, rowGroups: [],
        rowGroupOffset: 0, rowGroupLimit: 0, rowGroupTotal: 0, columnPaths: {}, columnChunks: {},
        pages: {}, preview: null, pageDetail: null, query: null
      };
    }),
    bindActions: input => {
      if (input.targetKind !== targetKind) throw new Error("Plugin actions require their own target");
      return Object.freeze({
        ...input.sharedActions, ...input.parquetLevelActions,
        targetKind, pickFile: input.openTarget
      });
    },
    projectPreview: definition.preview?.projectPreview ?? (() => ({
      kind: "notProvided",
      targetKind, action: "preview"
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
  } satisfies CompleteFrontendBehavior);
}

/** Internal mounting form: the declaration alone supplies the compiled identity. */
export function bindCompiledPlugin(declaration: PluginDeclaration, frontend: CompleteFrontendBehavior,
  contributions: PluginCapabilities): CompiledPlugin {
  const renderFile = (input: FormatFilePresentationInput): ReactNode => {
    if (input.route.kind !== declaration.targetKind) {
      throw new Error("A plugin cannot render another target kind's File Route");
    }
    if (input.route.page.page === "plugin") {
      if (input.route.page.providerId !== declaration.providerId
        || !frontend.acceptPrivateFileRoute?.(input.route.page.key)
        || !frontend.renderFile) {
        throw new Error("The plugin did not admit this private File Route");
      }
      return frontend.renderFile(input);
    }
    // An Inspection Document page is drawn by the plugin's own definition,
    // which admitted it through its route projection.
    if (input.route.page.page === "document") {
      if (!frontend.renderFile) throw new Error("The plugin presents no Inspection Document pages");
      return frontend.renderFile(input);
    }
    const render = input.route.page.page === "overview"
      ? contributions.open.render
      : contributions.metadataPreview?.render;
    if (!render) throw new Error("The plugin has no renderer for this File Route");
    return render(input);
  };
  const queryFunctionId = declaration.capabilities.includes("query")
    ? declaredFunction(declaration, "query") : undefined;
  return Object.freeze({ declaration: Object.freeze(declaration), contributions,
    frontend: Object.freeze({ ...frontend, renderFile, pluginContributions: contributions, descriptor: Object.freeze({
      targetKind: declaration.targetKind,
      formatId: declaration.formatId,
      pluginId: declaration.pluginId,
      providerId: declaration.providerId,
      functionIds: declaration.functionIds,
      capabilities: declaration.capabilities,
      queryFunctionId,
    }) }),
  });
}
