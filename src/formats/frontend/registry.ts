import { dispatchFormatOperation } from "../../api/formatOperation";
import type { FileRoute } from "../../types";
import { isBuiltInspectionFormat } from "../../buildSelection";
import {
  ALL_FORMAT_FUNCTION_IDS,
  FORMAT_FUNCTION_CATALOG,
  FORMAT_FUNCTION_REQUIRES,
  FormatCatalogError,
  MANAGED_FORMAT_TARGET_KINDS,
  catalogFunctionIdsForFormat,
  formatIdForTargetKind,
  isKnownFormatFunctionId,
  isManagedFormatTargetKind,
  validateFormatCatalog,
  type FormatFunctionId,
  type ManagedFormatId,
  type ManagedFormatTargetKind,
} from "./catalog";
import {
  admitFormatCapabilityDirectory,
  decodeFormatCapabilityDirectory,
  FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES,
  type AdmittedCapabilityDirectory,
  type AdmittedWorkerEntry,
  type FormatCapabilityDirectory,
  type WorkerAvailabilityStatus,
} from "./directory";
import { PLUGIN_CAPABILITY_NAMES, validatePluginCapabilities, type PluginCapabilityName } from "./pluginCapabilities";
import type { LegacyFormatFrontendModule } from "./legacySessionIO";
import { BUNDLED_FORMAT_FRONTEND_MODULES } from "./bundled.generated";
import { PARQUET_CAPABILITY_FUNCTIONS } from "./plugins.generated";
import {
  FormatFrontendError,
  freezeRouteProjection,
  isRequestableCallability,
  projectFormatNativeAction,
  type FormatCapabilities,
  type FormatCapabilityPhase,
  type FormatCapabilityProjection,
  type FormatFrontendModule,
  type FormatFrontendRouteProjection,
  type FormatFunctionCallability,
  type FormatProviderSelection,
  type ProjectedFormatFunction,
} from "./types";

export { BUNDLED_FORMAT_FRONTEND_MODULES } from "./bundled.generated";

export type FormatFrontendModuleMap = ReadonlyMap<ManagedFormatTargetKind, readonly FormatFrontendModule[]>;

function objectRecord(value: unknown): Readonly<Record<string, unknown>> | null {
  return typeof value === "object" && value !== null
    ? value as Readonly<Record<string, unknown>>
    : null;
}

function sameSet(left: readonly string[], right: readonly string[]): boolean {
  if (left.length !== right.length) return false;
  const seen = new Set(left);
  return seen.size === left.length && right.every((id) => seen.has(id));
}

/**
 * Cross-check the compiled modules against the generated catalog. Each V2
 * plugin owns its declared capability Functions; legacy modules still own a
 * complete format. A failure is a build defect, not a Worker state.
 */
export function validateFormatFrontendRegistry(
  modules: readonly FormatFrontendModule[] = BUNDLED_FORMAT_FRONTEND_MODULES,
): FormatFrontendModuleMap {
  try {
    validateFormatCatalog();
  } catch (error) {
    if (error instanceof FormatCatalogError) {
      throw new FormatFrontendError("invalidCatalog", error.message);
    }
    throw error;
  }
  if (!Array.isArray(modules)) {
    throw new FormatFrontendError("invalidModule", "Frontend modules must be an array");
  }
  const byTarget = new Map<ManagedFormatTargetKind, FormatFrontendModule[]>();
  const owners = new Set<string>();
  const pluginIds = new Set<string>();
  const providerIds = new Set<string>();
  for (const rawModule of modules as readonly unknown[]) {
    const moduleValue = objectRecord(rawModule);
    const descriptorValue = objectRecord(moduleValue?.descriptor);
    const sessionStateValue = objectRecord(moduleValue?.sessionState);
    const fileStateValue = objectRecord(moduleValue?.fileState);
    if (
      moduleValue === null
      || descriptorValue === null
      || !isManagedFormatTargetKind(descriptorValue.targetKind)
      || !Array.isArray(descriptorValue.functionIds)
      || typeof moduleValue.projectRoute !== "function"
      || (moduleValue.acceptPrivateFileRoute !== undefined
        && typeof moduleValue.acceptPrivateFileRoute !== "function")
      || (moduleValue.sessionState !== undefined && (
        sessionStateValue === null
        || typeof sessionStateValue.create !== "function"
        || (sessionStateValue.readQuickLook !== undefined
          && typeof sessionStateValue.readQuickLook !== "function")
        || (sessionStateValue.transitionQuickLook !== undefined
          && (typeof sessionStateValue.transitionQuickLook !== "function"
            || sessionStateValue.readQuickLook === undefined
            || typeof sessionStateValue.discardPending !== "function"))
        || (sessionStateValue.discardPending !== undefined
          && typeof sessionStateValue.discardPending !== "function")
        || (sessionStateValue.readRowGroups === undefined)
          !== (sessionStateValue.withRowGroups === undefined)
        || (sessionStateValue.readRowGroups !== undefined
          && typeof sessionStateValue.readRowGroups !== "function")
        || (sessionStateValue.withRowGroups !== undefined
          && typeof sessionStateValue.withRowGroups !== "function")
        || (sessionStateValue.readColumns === undefined)
          !== (sessionStateValue.transitionColumns === undefined)
        || (sessionStateValue.readColumns !== undefined
          && typeof sessionStateValue.readColumns !== "function")
        || (sessionStateValue.transitionColumns !== undefined
          && typeof sessionStateValue.transitionColumns !== "function")
        || (sessionStateValue.readPages === undefined)
          !== (sessionStateValue.transitionPages === undefined)
        || (sessionStateValue.readPages !== undefined
          && typeof sessionStateValue.readPages !== "function")
        || (sessionStateValue.transitionPages !== undefined
          && typeof sessionStateValue.transitionPages !== "function")
        || (sessionStateValue.readStructuralPending !== undefined
          && typeof sessionStateValue.readStructuralPending !== "function")
        || (sessionStateValue.transitionStructure !== undefined
          && (typeof sessionStateValue.transitionStructure !== "function"
            || typeof sessionStateValue.readStructuralPending !== "function"
            || typeof sessionStateValue.navigateStructure !== "function"
            || typeof sessionStateValue.discardPending !== "function"))
        || (sessionStateValue.navigateStructure !== undefined
          && typeof sessionStateValue.navigateStructure !== "function")
      ))
      || (moduleValue.fileState !== undefined && (
        fileStateValue === null
        || typeof fileStateValue.create !== "function"
        || (fileStateValue.readQuickLookUi === undefined)
          !== (fileStateValue.transitionQuickLookUi === undefined)
        || (fileStateValue.readQuickLookUi !== undefined
          && typeof fileStateValue.readQuickLookUi !== "function")
        || (fileStateValue.transitionQuickLookUi !== undefined
          && typeof fileStateValue.transitionQuickLookUi !== "function")
        || (fileStateValue.readPreview === undefined)
          !== (fileStateValue.withPreview === undefined)
        || (fileStateValue.readPreview !== undefined
          && typeof fileStateValue.readPreview !== "function")
        || (fileStateValue.withPreview !== undefined
          && typeof fileStateValue.withPreview !== "function")
        || (fileStateValue.readPageDetail === undefined)
          !== (fileStateValue.withPageDetail === undefined)
        || (fileStateValue.readPageDetail !== undefined
          && typeof fileStateValue.readPageDetail !== "function")
        || (fileStateValue.withPageDetail !== undefined
          && typeof fileStateValue.withPageDetail !== "function")
        || (fileStateValue.transitionPageDetail !== undefined
          && (typeof fileStateValue.transitionPageDetail !== "function"
            || fileStateValue.readPageDetail === undefined
            || fileStateValue.withPageDetail === undefined))
        || (fileStateValue.transitionPreview !== undefined
          && (typeof fileStateValue.transitionPreview !== "function"
            || fileStateValue.readPreview === undefined
            || fileStateValue.withPreview === undefined))
      ))
      || (moduleValue.renderFile !== undefined && typeof moduleValue.renderFile !== "function")
      || (moduleValue.projectData !== undefined && typeof moduleValue.projectData !== "function")
      || (moduleValue.projectLegacyData !== undefined && typeof moduleValue.projectLegacyData !== "function")
      || (moduleValue.projectPreview !== undefined && typeof moduleValue.projectPreview !== "function")
      || (moduleValue.readPreview !== undefined && typeof moduleValue.readPreview !== "function")
      || (moduleValue.readScopedPreview !== undefined && typeof moduleValue.readScopedPreview !== "function")
      || (moduleValue.projectQuickLook !== undefined && typeof moduleValue.projectQuickLook !== "function")
      || (moduleValue.projectPageIntrospect !== undefined
        && typeof moduleValue.projectPageIntrospect !== "function")
      || (moduleValue.projectStreamIntrospect !== undefined
        && typeof moduleValue.projectStreamIntrospect !== "function")
      || (moduleValue.projectBlockDetail !== undefined
        && typeof moduleValue.projectBlockDetail !== "function")
      || (moduleValue.createSessionIO !== undefined && typeof moduleValue.createSessionIO !== "function")
      || (moduleValue.createScopedSessionIO !== undefined && typeof moduleValue.createScopedSessionIO !== "function")
      || (moduleValue.bindActions !== undefined && typeof moduleValue.bindActions !== "function")
      || (moduleValue.routeLabel !== undefined && typeof moduleValue.routeLabel !== "function")
      || (moduleValue.defaultQuery !== undefined && typeof moduleValue.defaultQuery !== "function")
      || (moduleValue.projectSectionRoute !== undefined
        && typeof moduleValue.projectSectionRoute !== "function")
      || (moduleValue.projectLegacySectionRoute !== undefined
        && typeof moduleValue.projectLegacySectionRoute !== "function")
      || (moduleValue.queryCompletionFields !== undefined
        && typeof moduleValue.queryCompletionFields !== "function")
      || (moduleValue.projectQuickLookOutlineIds !== undefined
        && typeof moduleValue.projectQuickLookOutlineIds !== "function")
      || (moduleValue.projectNavigation !== undefined
        && typeof moduleValue.projectNavigation !== "function")
      || (moduleValue.projectOutline !== undefined && typeof moduleValue.projectOutline !== "function")
      || (moduleValue.outlineAncestorIds !== undefined
        && typeof moduleValue.outlineAncestorIds !== "function")
      || (moduleValue.outlineLoadIsAvailable !== undefined
        && typeof moduleValue.outlineLoadIsAvailable !== "function")
      || (moduleValue.outlineRouteAllowsExpansion !== undefined
        && typeof moduleValue.outlineRouteAllowsExpansion !== "function")
      || (moduleValue.projectBreadcrumbs !== undefined
        && typeof moduleValue.projectBreadcrumbs !== "function")
    ) {
      throw new FormatFrontendError("invalidModule", "Invalid format frontend module");
    }
    const targetKind = descriptorValue.targetKind;
    const pluginId = descriptorValue.pluginId;
    const providerId = descriptorValue.providerId;
    const complete = typeof pluginId === "string";
    if (complete && (targetKind !== "parquetFile" || !/^[a-z][a-z0-9-]{0,63}$/.test(pluginId)
      || typeof providerId !== "string" || !/^[A-Za-z0-9][A-Za-z0-9._:-]{0,95}$/.test(providerId)
      || pluginIds.has(pluginId) || providerIds.has(providerId))) {
      throw new FormatFrontendError("invalidModule", "Invalid or duplicate compiled plugin identity");
    }
    if (byTarget.has(targetKind) && (!complete
      || byTarget.get(targetKind)!.some(module => !module.descriptor.pluginId))) {
      throw new FormatFrontendError("duplicateTargetKind", `Duplicate frontend module for ${targetKind}`);
    }
    if (complete) {
      pluginIds.add(pluginId);
      providerIds.add(providerId as string);
      if (!Array.isArray(descriptorValue.capabilities)
        || descriptorValue.capabilities.some(name => !PLUGIN_CAPABILITY_NAMES.includes(name))
        || !moduleValue.pluginContributions) {
        throw new FormatFrontendError("invalidModule", "Plugin capability implementation is missing");
      }
      validatePluginCapabilities(descriptorValue.capabilities as PluginCapabilityName[],
        moduleValue.pluginContributions as NonNullable<FormatFrontendModule["pluginContributions"]>);
      const required = [
        "renderFile", "projectData", "projectPreview", "createScopedSessionIO", "bindActions",
        "routeLabel", "projectSectionRoute", "projectNavigation", "projectOutline",
        "outlineAncestorIds", "outlineLoadIsAvailable", "outlineRouteAllowsExpansion",
        "projectBreadcrumbs",
      ] as const;
      const groups = descriptorValue.capabilities as PluginCapabilityName[];
      const missingDataRead = groups.includes("dataPreview")
        && typeof moduleValue.readScopedPreview !== "function";
      const missingQueryPolicy = groups.includes("query")
        && (typeof moduleValue.defaultQuery !== "function"
          || typeof moduleValue.queryCompletionFields !== "function");
      if (moduleValue.createSessionIO !== undefined
        || moduleValue.projectLegacyData !== undefined
        || moduleValue.projectLegacySectionRoute !== undefined
        || required.some(name => typeof moduleValue[name] !== "function")
        || missingDataRead || missingQueryPolicy) {
        throw new FormatFrontendError("invalidModule", "Complete plugin frontend behavior is missing");
      }
    }
    const formatId = formatIdForTargetKind(targetKind);
    if (descriptorValue.formatId !== formatId) {
      throw new FormatFrontendError(
        "frontendOwnerMismatch",
        `${targetKind} module must present format ${formatId}`,
      );
    }
    const functionIds: FormatFunctionId[] = [];
    for (const candidate of descriptorValue.functionIds) {
      if (!isKnownFormatFunctionId(candidate)) {
        throw new FormatFrontendError(
          "unknownFunction",
          `Frontend module owns unknown function ${String(candidate)}`,
        );
      }
      if (owners.has(`${complete ? pluginId : "legacy"}:${candidate}`) || functionIds.includes(candidate)) {
        throw new FormatFrontendError(
          "duplicateFunctionOwner",
          `Function ${candidate} has more than one frontend owner`,
        );
      }
      if (FORMAT_FUNCTION_CATALOG.get(candidate)?.ownerFormatId !== formatId) {
        throw new FormatFrontendError(
          "frontendOwnerMismatch",
          `Function ${candidate} belongs to another format, not ${formatId}`,
        );
      }
      functionIds.push(candidate);
    }
    if ((!complete && !sameSet(functionIds, catalogFunctionIdsForFormat(formatId)))
      || (complete && (!sameSet(functionIds,
        (descriptorValue.capabilities as PluginCapabilityName[]).flatMap(name => PARQUET_CAPABILITY_FUNCTIONS[name]))
        || functionIds.some(id =>
        FORMAT_FUNCTION_REQUIRES[id].some(required => !functionIds.includes(required)))))) {
      throw new FormatFrontendError(
        "incompleteModuleOwnership",
        `${targetKind} module must declare exactly the catalog functions of ${formatId}`,
      );
    }
    for (const id of functionIds) owners.add(`${complete ? pluginId : "legacy"}:${id}`);
    const queryFunctionId = complete && !functionIds.includes(`${formatId}.query` as FormatFunctionId)
      ? undefined : `${formatId}.query` as FormatFunctionId;
    if (descriptorValue.queryFunctionId !== queryFunctionId) {
      throw new FormatFrontendError(
        "invalidModule",
        `${targetKind} must declare ${queryFunctionId} as its Query function`,
      );
    }
    if (complete ? moduleValue.dispatchOperation !== undefined
      : moduleValue.dispatchOperation !== dispatchFormatOperation) {
      throw new FormatFrontendError(
        "invalidModule",
        `${targetKind} has an invalid format operation transport`,
      );
    }
    if (complete && moduleValue.createSessionIO !== undefined) {
      throw new FormatFrontendError("invalidModule", `${targetKind} exposed legacy Workspace Session I/O`);
    }
    if (!complete && (moduleValue.projectData !== undefined
      || moduleValue.projectSectionRoute !== undefined
      || typeof moduleValue.projectLegacyData !== "function")) {
      throw new FormatFrontendError("invalidModule", `${targetKind} has an invalid legacy projection`);
    }
    const projectRoute = moduleValue.projectRoute as FormatFrontendModule["projectRoute"];
    const validated = Object.freeze({
      descriptor: Object.freeze({
        targetKind,
        formatId,
        ...(complete ? { pluginId: pluginId as string, providerId: providerId as string, legacyDefault: descriptorValue.legacyDefault === true, capabilities: descriptorValue.capabilities as readonly PluginCapabilityName[] } : {}),
        functionIds: Object.freeze([...functionIds]),
        queryFunctionId,
      }),
      pluginContributions: moduleValue.pluginContributions as FormatFrontendModule["pluginContributions"],
      ...(complete ? {} : { dispatchOperation: dispatchFormatOperation }),
      projectRoute: (route: FileRoute, capabilities: FormatCapabilities) => (
        projectRoute(route, capabilities)
      ),
      renderFile: moduleValue.renderFile as FormatFrontendModule["renderFile"],
      ...(complete
        ? { projectData: moduleValue.projectData as FormatFrontendModule["projectData"] }
        : { projectLegacyData: moduleValue.projectLegacyData as LegacyFormatFrontendModule["projectLegacyData"] }),
      projectPreview: moduleValue.projectPreview as FormatFrontendModule["projectPreview"],
      readPreview: moduleValue.readPreview as FormatFrontendModule["readPreview"],
      readScopedPreview: moduleValue.readScopedPreview as FormatFrontendModule["readScopedPreview"],
      projectQuickLook: moduleValue.projectQuickLook as FormatFrontendModule["projectQuickLook"],
      projectPageIntrospect: moduleValue.projectPageIntrospect as FormatFrontendModule["projectPageIntrospect"],
      projectStreamIntrospect: moduleValue.projectStreamIntrospect as FormatFrontendModule["projectStreamIntrospect"],
      projectBlockDetail: moduleValue.projectBlockDetail as FormatFrontendModule["projectBlockDetail"],
      ...(!complete ? { createSessionIO: moduleValue.createSessionIO as LegacyFormatFrontendModule["createSessionIO"] } : {}),
      createScopedSessionIO: moduleValue.createScopedSessionIO as FormatFrontendModule["createScopedSessionIO"],
      bindActions: moduleValue.bindActions as FormatFrontendModule["bindActions"],
      routeLabel: moduleValue.routeLabel as FormatFrontendModule["routeLabel"],
      defaultQuery: moduleValue.defaultQuery as FormatFrontendModule["defaultQuery"],
      ...(complete
        ? { projectSectionRoute: moduleValue.projectSectionRoute as FormatFrontendModule["projectSectionRoute"] }
        : { projectLegacySectionRoute: moduleValue.projectLegacySectionRoute as LegacyFormatFrontendModule["projectLegacySectionRoute"] }),
      queryCompletionFields: moduleValue.queryCompletionFields as FormatFrontendModule["queryCompletionFields"],
      projectQuickLookOutlineIds: moduleValue.projectQuickLookOutlineIds as FormatFrontendModule["projectQuickLookOutlineIds"],
      projectNavigation: moduleValue.projectNavigation as FormatFrontendModule["projectNavigation"],
      projectOutline: moduleValue.projectOutline as FormatFrontendModule["projectOutline"],
      outlineAncestorIds: moduleValue.outlineAncestorIds as FormatFrontendModule["outlineAncestorIds"],
      outlineLoadIsAvailable: moduleValue.outlineLoadIsAvailable as FormatFrontendModule["outlineLoadIsAvailable"],
      outlineRouteAllowsExpansion: moduleValue.outlineRouteAllowsExpansion as FormatFrontendModule["outlineRouteAllowsExpansion"],
      projectBreadcrumbs: moduleValue.projectBreadcrumbs as FormatFrontendModule["projectBreadcrumbs"],
    });
    byTarget.set(targetKind, [...(byTarget.get(targetKind) ?? []), validated]);
  }
  for (const targetKind of MANAGED_FORMAT_TARGET_KINDS.filter((kind) => (
    isBuiltInspectionFormat(formatIdForTargetKind(kind))
  ))) {
    if (!byTarget.has(targetKind)) {
      throw new FormatFrontendError(
        "incompleteModuleOwnership",
        `No frontend module presents ${targetKind}`,
      );
    }
  }
  return byTarget;
}

/**
 * The selected presentation owner for one target; no runtime discovery occurs.
 * Pass the Session's producer whenever one exists: with several compiled
 * Parquet plugins only the producer may read its own Open evidence and routes.
 * `modules` replaces the bundled registry in tests.
 */
export function bundledFormatFrontendModule(
  targetKind: ManagedFormatTargetKind,
  provider?: FormatProviderSelection,
  modules?: readonly FormatFrontendModule[],
): FormatFrontendModule {
  const module = selectFrontendModule(moduleMap(modules), targetKind, provider);
  if (!module) {
    throw new FormatFrontendError(
      "incompleteModuleOwnership",
      `No selected frontend module presents ${targetKind}`,
    );
  }
  return module;
}

function selectFrontendModule(
  modules: FormatFrontendModuleMap,
  targetKind: ManagedFormatTargetKind,
  provider?: FormatProviderSelection | null,
): FormatFrontendModule | undefined {
  const candidates = modules.get(targetKind) ?? [];
  const matched = provider
    ? candidates.filter(module => !module.descriptor.providerId || module.descriptor.providerId === provider.workerGroupId)
    : candidates.length === 1 ? candidates : candidates.filter(module => module.descriptor.legacyDefault);
  return matched.length === 1 ? matched[0] : undefined;
}

let bundledModuleMap: FormatFrontendModuleMap | null = null;

function moduleMap(modules?: readonly FormatFrontendModule[] | FormatFrontendModuleMap): FormatFrontendModuleMap {
  if (modules instanceof Map) return modules;
  if (modules === undefined) {
    bundledModuleMap ??= validateFormatFrontendRegistry();
    return bundledModuleMap;
  }
  return validateFormatFrontendRegistry(modules as readonly FormatFrontendModule[]);
}

export interface FormatCapabilityInputs {
  readonly defaultPlugins?: { readonly parquet: string | null };
  readonly phase: FormatCapabilityPhase;
  readonly admitted: AdmittedCapabilityDirectory | null;
  readonly fault: { readonly code: string } | null;
}

const REQUESTABLE_STATUSES = new Set<WorkerAvailabilityStatus>([
  "checking",
  "notStarted",
  "starting",
  "ready",
]);

function firstDiagnosticCode(worker: AdmittedWorkerEntry): string | null {
  return worker.entry.diagnostics[0]?.code ?? null;
}

function unavailable(
  reason: Extract<FormatFunctionCallability, { state: "unavailable" }>["reason"],
  entryReference: string | null,
  code: string | null,
): FormatFunctionCallability {
  return Object.freeze({ state: "unavailable", reason, entryReference, code });
}

function deriveCallability(
  inputs: FormatCapabilityInputs,
  functionId: FormatFunctionId,
  provider: FormatProviderSelection | null,
): { callability: FormatFunctionCallability; worker: AdmittedWorkerEntry | null } {
  if (inputs.fault !== null) {
    return { callability: unavailable("syncFault", null, inputs.fault.code), worker: null };
  }
  const admitted = inputs.admitted;
  if (inputs.phase === "syncing" || admitted === null) {
    return { callability: Object.freeze({ state: "syncing" }), worker: null };
  }
  if (admitted.rootRejection !== null) {
    return {
      callability: unavailable("rootRejected", null, admitted.rootRejection.code),
      worker: null,
    };
  }
  const root = admitted.directory.root;
  if (root.status === "failed") {
    return {
      callability: unavailable("rootFailed", null, root.diagnostics[0]?.code ?? null),
      worker: null,
    };
  }
  if (root.status === "stopping") {
    return { callability: unavailable("rootStopping", null, null), worker: null };
  }
  const candidates = admitted.workers.filter((candidate) => (
    (candidate.entry.expectedFunctionIds.includes(functionId)
      || candidate.entry.verifiedFunctionIds.includes(functionId))
    && (provider === null || (
      candidate.entry.verifiedWorkerGroupId === provider.workerGroupId
      && (provider.entryReference === undefined || candidate.entry.entryReference === provider.entryReference)
    ))
  ));
  if (candidates.length > 1) {
    return { callability: unavailable("workerRejected", null, "ambiguousProvider"), worker: null };
  }
  const worker = candidates[0] ?? null;
  if (worker === null) {
    return { callability: unavailable("notDeclared", null, null), worker: null };
  }
  const reference = worker.entry.entryReference;
  if (provider?.epochReference !== undefined && worker.entry.epochReference !== provider.epochReference) {
    return { callability: unavailable("workerFailed", reference, "workerEpochMismatch"), worker };
  }
  if (worker.rejection !== null) {
    return { callability: unavailable("workerRejected", reference, worker.rejection.code), worker };
  }
  const status = worker.entry.status;
  if (status === "failed") {
    return {
      callability: unavailable("workerFailed", reference, firstDiagnosticCode(worker)),
      worker,
    };
  }
  if (status === "stopping") {
    return { callability: unavailable("workerStopping", reference, null), worker };
  }
  if (!REQUESTABLE_STATUSES.has(status)) {
    return { callability: unavailable("workerFailed", reference, null), worker };
  }
  return {
    callability: Object.freeze({
      state: "requestable",
      workerStatus: status,
      entryReference: reference,
      epochReference: worker.entry.epochReference,
    }),
    worker,
  };
}

function canonicalProjectedFunction(
  value: unknown,
  module: FormatFrontendModule,
  capabilities: FormatCapabilities,
): ProjectedFormatFunction {
  const projected = objectRecord(value);
  if (projected === null || !isKnownFormatFunctionId(projected.functionId)) {
    throw new FormatFrontendError(
      "invalidProjection",
      `${module.descriptor.targetKind} returned an invalid required function`,
    );
  }
  const live = capabilities.capability(projected.functionId).callability;
  // A complete plugin may omit an optional capability while its shared File
  // renderer still asks whether that route is available. Keep the route as a
  // non-requestable address; it must never become a native Function call.
  const optionalMissing = module.descriptor.pluginId !== undefined
    && FORMAT_FUNCTION_CATALOG.get(projected.functionId)?.owner === module.descriptor.targetKind
    && live.state === "unavailable"
    && live.reason === "notDeclared"
    && live.code === "pluginCapabilityNotProvided";
  if (!module.descriptor.functionIds.includes(projected.functionId) && !optionalMissing) {
    throw new FormatFrontendError(
      "undeclaredProjectedFunction",
      `${module.descriptor.targetKind} projected undeclared function ${projected.functionId}`,
    );
  }
  if (projected.callability !== live) {
    throw new FormatFrontendError(
      "projectionCallabilityMismatch",
      `${module.descriptor.targetKind} projected a stale callability for ${projected.functionId}`,
    );
  }
  return Object.freeze({ functionId: projected.functionId, callability: live });
}

class LiveFormatCapabilities implements FormatCapabilities {
  readonly phase: FormatCapabilityPhase;
  readonly directory: FormatCapabilityDirectory | null;
  readonly #inputs: FormatCapabilityInputs;
  readonly #modules: FormatFrontendModuleMap;
  readonly #cache = new Map<FormatFunctionId, FormatCapabilityProjection>();
  readonly #provider: FormatProviderSelection | null;
  readonly #providerFacades = new Map<string, FormatCapabilities>();

  constructor(inputs: FormatCapabilityInputs, modules: FormatFrontendModuleMap, provider: FormatProviderSelection | null = null) {
    this.phase = inputs.phase;
    this.directory = inputs.admitted?.directory ?? null;
    this.#inputs = inputs;
    this.#modules = modules;
    this.#provider = provider === null ? null : Object.freeze({ ...provider });
    Object.freeze(this);
  }

  forProvider(provider: FormatProviderSelection): FormatCapabilities {
    const key = JSON.stringify([provider.workerGroupId, provider.entryReference, provider.epochReference]);
    let facade = this.#providerFacades.get(key);
    if (facade === undefined) {
      facade = new LiveFormatCapabilities(this.#inputs, this.#modules, provider);
      this.#providerFacades.set(key, facade);
    }
    return facade;
  }

  private selectedModule(targetKind: ManagedFormatTargetKind): FormatFrontendModule | undefined {
    if (this.#provider === null && targetKind === "parquetFile" && this.#inputs.defaultPlugins !== undefined) {
      return this.#modules.get(targetKind)?.find(module => module.descriptor.pluginId === this.#inputs.defaultPlugins?.parquet);
    }
    return selectFrontendModule(this.#modules, targetKind, this.#provider);
  }

  private selectedProvider(targetKind: ManagedFormatTargetKind, module: FormatFrontendModule | undefined): FormatProviderSelection | null {
    if (this.#provider !== null) return this.#provider;
    if (targetKind === "parquetFile" && this.#inputs.defaultPlugins !== undefined && module?.descriptor.providerId) {
      return { workerGroupId: module.descriptor.providerId };
    }
    return null;
  }

  frontendModule(targetKind: ManagedFormatTargetKind): FormatFrontendModule {
    const module = this.selectedModule(targetKind);
    if (!module) throw new FormatFrontendError("incompleteModuleOwnership", `No compiled plugin presents ${targetKind} for this provider`);
    return module;
  }

  capability(functionId: FormatFunctionId): FormatCapabilityProjection {
    const cached = this.#cache.get(functionId);
    if (cached !== undefined) return cached;
    const entry = FORMAT_FUNCTION_CATALOG.get(functionId);
    if (entry === undefined) {
      throw new FormatFrontendError(
        "unknownFunction",
        `Unknown format function ${String(functionId)}`,
      );
    }
    const module = this.selectedModule(entry.owner);
    const declared = module?.descriptor.functionIds.includes(functionId);
    const { callability, worker } = declared
      ? deriveCallability(this.#inputs, functionId, this.selectedProvider(entry.owner, module))
      : { callability: unavailable("notDeclared", null, module ? "pluginCapabilityNotProvided"
          : this.#inputs.defaultPlugins?.parquet === null ? "pluginDefaultsUnresolved" : "pluginDefaultNotSelected"), worker: null };
    const projection: FormatCapabilityProjection = Object.freeze({
      functionId,
      owner: entry.owner,
      callability,
      implementation: worker?.implementations.get(functionId)?.[0] ?? null,
    });
    this.#cache.set(functionId, projection);
    return projection;
  }

  requireRequestable(functionId: FormatFunctionId): FormatCapabilityProjection {
    const projection = this.capability(functionId);
    if (!isRequestableCallability(projection.callability)) {
      throw new FormatFrontendError(
        "functionUnavailable",
        `Format function ${functionId} is ${projection.callability.state}`,
      );
    }
    return projection;
  }

  projectRoute(route: FileRoute): FormatFrontendRouteProjection {
    const routeValue = objectRecord(route);
    const targetKind = routeValue?.kind;
    if (!isManagedFormatTargetKind(targetKind)) {
      throw new FormatFrontendError(
        "unsupportedTargetKind",
        `No frontend module for ${String(targetKind)}`,
      );
    }
    const module = this.selectedModule(targetKind);
    if (module === undefined) {
      throw new FormatFrontendError(
        "unsupportedTargetKind",
        `No frontend module for ${targetKind}`,
      );
    }
    const projection: unknown = module.projectRoute(route, this);
    const value = objectRecord(projection);
    if (value === null) {
      throw new FormatFrontendError(
        "invalidProjection",
        `${targetKind} returned a non-object projection`,
      );
    }
    if (value.targetKind !== targetKind) {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        `${targetKind} projected target ${String(value.targetKind)}`,
      );
    }
    return freezeRouteProjection(
      targetKind,
      canonicalProjectedFunction(value.required, module, this),
    );
  }

  projectQuery(targetKind: ManagedFormatTargetKind) {
    const module = this.selectedModule(targetKind);
    if (module === undefined) {
      throw new FormatFrontendError(
        "unsupportedTargetKind",
        `No frontend module for ${String(targetKind)}`,
      );
    }
    return projectFormatNativeAction(this, targetKind, "query", module.descriptor.queryFunctionId ?? null);
  }

  projectGeneration(targetKind: ManagedFormatTargetKind) {
    const module = this.selectedModule(targetKind);
    if (!module) {
      if (targetKind === "parquetFile" && this.#inputs.defaultPlugins !== undefined) {
        const candidate = [...FORMAT_FUNCTION_CATALOG.values()].find(entry =>
          entry.owner === targetKind && entry.buildGroup === "generate");
        return projectFormatNativeAction(this, targetKind, "generate", candidate?.functionId ?? null);
      }
      throw new FormatFrontendError("unsupportedTargetKind", `No frontend module for ${targetKind}`);
    }
    const writers = module.descriptor.functionIds.filter(id => FORMAT_FUNCTION_CATALOG.get(id)?.buildGroup === "generate");
    if (writers.length > 1) throw new FormatFrontendError("invalidModule", `Multiple Generate Functions for ${targetKind}`);
    return projectFormatNativeAction(this, targetKind, "generate", writers[0] ?? null);
  }
}

/** One immutable facade for one realm state; the store replaces it atomically. */
export function createFormatCapabilities(
  inputs: FormatCapabilityInputs,
  modules?: readonly FormatFrontendModule[] | FormatFrontendModuleMap,
): FormatCapabilities {
  return new LiveFormatCapabilities(inputs, moduleMap(modules));
}

/** Decode, admit and project one directory wire value in one step. */
export function createFormatCapabilitiesFromDirectory(
  wire: unknown,
  modules?: readonly FormatFrontendModule[] | FormatFrontendModuleMap,
  expected = FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES,
): FormatCapabilities {
  const admitted = admitFormatCapabilityDirectory(decodeFormatCapabilityDirectory(wire), expected);
  return createFormatCapabilities({ phase: "synced", admitted, fault: null }, modules);
}

export interface ReducedFormatFrontendSelection {
  /** Functions one ready test Worker declares; omitted known IDs are undeclared. */
  readonly declared?: readonly string[];
  /** Replacement modules by target kind; the bundled module fills every other format. */
  readonly modules?: readonly FormatFrontendModule[];
  readonly workerStatus?: WorkerAvailabilityStatus;
}

export const TEST_WORKER_ENTRY_REFERENCE = "worker-entry-test";
export const TEST_WORKER_EPOCH_REFERENCE = "worker-entry-test:1";

/** One ready test Worker declaring exactly `declared`; intended for focused matrices. */
export function createReducedFormatFrontendsForTest({
  declared = [],
  modules,
  workerStatus = "ready",
}: ReducedFormatFrontendSelection = {}): FormatCapabilities {
  const ids: FormatFunctionId[] = [];
  for (const id of declared) {
    if (!isKnownFormatFunctionId(id)) {
      throw new FormatFrontendError("unknownFunction", `Unknown format function ${id}`);
    }
    if (ids.includes(id)) {
      throw new FormatFrontendError("duplicateFunctionOwner", `Duplicate declared function ${id}`);
    }
    ids.push(id);
  }
  for (const id of ids) {
    for (const required of FORMAT_FUNCTION_REQUIRES[id]) {
      if (!ids.includes(required)) {
        throw new FormatFrontendError(
          "unknownFunctionDependency",
          `Declared function ${id} requires undeclared ${required}`,
        );
      }
    }
  }
  const formatIds = [...new Set(ids.map((id) => FORMAT_FUNCTION_CATALOG.get(id)!.ownerFormatId))];
  const identity = FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES[0];
  if (identity === undefined) throw new FormatFrontendError("invalidCatalog", "No generated identity");
  const verified = workerStatus === "ready" || workerStatus === "starting" || workerStatus === "stopping";
  const wire = {
    schemaVersion: "prisena-format-capability-directory-v1",
    streamId: "availability-test",
    revision: "1",
    root: {
      status: "ready",
      startupContract: {
        startupContractVersion: identity.startupContractVersion,
        startupContractDigestSha256: identity.startupContractDigestSha256,
      },
      functionCatalogSha256: identity.functionCatalogSha256,
      diagnostics: [],
    },
    workers: [{
      entryReference: TEST_WORKER_ENTRY_REFERENCE,
      entryId: "test-worker",
      displayName: "Test Worker",
      stateRevision: "1",
      launchPolicy: "eager",
      status: workerStatus,
      recovery: workerStatus === "failed" ? "retryable" : "none",
      ...(workerStatus === "ready" ? { epochReference: TEST_WORKER_EPOCH_REFERENCE } : {}),
      expectedFunctionIds: ids,
      ...(verified ? { verifiedPackageId: "test-package", verifiedWorkerGroupId: "test-group" } : {}),
      verifiedFormatIds: verified ? formatIds : [],
      verifiedFunctionIds: verified ? ids : [],
      diagnostics: workerStatus === "failed"
        ? [{ code: "workerLaunchFailed", subject: "test-worker" }]
        : [],
    }],
    implementations: [],
  };
  const merged = modules === undefined
    ? undefined
    : [
        ...modules,
        ...BUNDLED_FORMAT_FRONTEND_MODULES.filter((bundled) => (
          !modules.some((module) => module.descriptor.targetKind === bundled.descriptor.targetKind)
        )),
      ];
  return createFormatCapabilitiesFromDirectory(wire, merged);
}

/** Every catalog Function declared by one ready test Worker. */
export function createCompleteFormatFrontendsForTest(
  modules?: readonly FormatFrontendModule[],
): FormatCapabilities {
  return createReducedFormatFrontendsForTest({ declared: ALL_FORMAT_FUNCTION_IDS, modules });
}

export function formatIdOf(functionId: FormatFunctionId): ManagedFormatId {
  return FORMAT_FUNCTION_CATALOG.get(functionId)!.ownerFormatId;
}
