import type { FileRoute, TargetKind } from "../../types";
import { BUILD_GENERATE, BUILD_QUERY } from "../../buildSelection";
import {
  SELECTED_FORMAT_FUNCTION_IDS,
  formatFunctionBuildGroup,
  formatFunctionCapability,
  formatFunctionId,
  formatFunctionName,
  formatIdOfFunction,
  formatIdOfTargetKind,
  isKnownFormatFunctionId,
  missingFunctionPrerequisite,
  ownerTargetKindOfFunction,
  selectedManifestForPlugin,
  targetKindOfFormat,
  type FormatFunctionId,
} from "./catalog";
import {
  FORMAT_CAPABILITY_DIRECTORY_SCHEMA_VERSION,
  SELECTED_ADMISSION_PLUGINS,
  admitFormatCapabilityDirectory,
  decodeFormatCapabilityDirectory,
  type AdmittedCapabilityDirectory,
  type AdmittedWorkerEntry,
  type DirectoryAdmissionPlugin,
  type FormatCapabilityDirectory,
  type WorkerAvailabilityStatus,
} from "./directory";
import {
  PLUGIN_CAPABILITY_NAMES,
  pluginDeclaration,
  validatePluginCapabilities,
  type PluginCapabilityName,
} from "./pluginCapabilities";
import { BUNDLED_PLUGINS } from "./plugins.generated";
import {
  FormatFrontendError,
  freezeRouteProjection,
  isRequestableCallability,
  projectFormatNativeAction,
  projectedFunction,
  type FormatCapabilities,
  type FormatCapabilityPhase,
  type FormatCapabilityProjection,
  type FormatFrontendModule,
  type FormatFrontendRouteProjection,
  type FormatFunctionCallability,
  type FormatProviderSelection,
  type ProjectedFormatFunction,
} from "./types";

/** The selected plugins' compiled frontends, in `open.order`. */
export const BUNDLED_FORMAT_FRONTEND_MODULES: readonly FormatFrontendModule[] = Object.freeze(
  BUNDLED_PLUGINS.map((plugin) => plugin.frontend),
);

export type FormatFrontendModuleMap = ReadonlyMap<TargetKind, readonly FormatFrontendModule[]>;

/**
 * Plugin defaults for new requests, keyed by format identity. A format with
 * no entry has no configured default; `null` means Settings has not resolved.
 */
export type PluginDefaults = Readonly<Partial<Record<string, string | null>>>;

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
 * The manifest capability rules for one compiled Function roster: Open needs
 * Open and Recognize; Data Preview, Query and Generate need their own
 * Function; every other Function is a metadata read owned by Metadata Preview,
 * which then needs at least one.
 */
function followsCapabilityRules(
  formatId: string,
  capabilities: readonly PluginCapabilityName[],
  functionIds: readonly string[],
): boolean {
  if (functionIds.some((id) => formatIdOfFunction(id) !== formatId)) return false;
  const names = new Set(functionIds.map(formatFunctionName));
  const required: Readonly<Record<PluginCapabilityName, readonly string[]>> = {
    open: ["open", "recognize"],
    metadataPreview: [],
    dataPreview: ["preview"],
    query: ["query"],
    generate: ["generate"],
  };
  if (capabilities.some((capability) => required[capability].some((name) => !names.has(name)))) {
    return false;
  }
  if (functionIds.some((id) => !capabilities.includes(formatFunctionCapability(id)))) {
    return false;
  }
  return !capabilities.includes("metadataPreview")
    || functionIds.some((id) => formatFunctionCapability(id) === "metadataPreview");
}

/**
 * Cross-check compiled plugins against their manifests. Each plugin owns
 * exactly its manifest Functions this build compiles; a plugin without a
 * selected manifest (a test fixture) must still follow the manifest capability
 * rules. A failure is a build defect, not a Worker state.
 */
export function validateFormatFrontendRegistry(
  modules: readonly FormatFrontendModule[] = BUNDLED_FORMAT_FRONTEND_MODULES,
): FormatFrontendModuleMap {
  if (!Array.isArray(modules)) {
    throw new FormatFrontendError("invalidModule", "Frontend modules must be an array");
  }
  const byTarget = new Map<TargetKind, FormatFrontendModule[]>();
  const pluginIds = new Set<string>();
  const providerIds = new Set<string>();
  for (const rawModule of modules as readonly unknown[]) {
    const moduleValue = objectRecord(rawModule);
    const descriptorValue = objectRecord(moduleValue?.descriptor);
    const queryValue = objectRecord(moduleValue?.query);
    const renderersValue = objectRecord(moduleValue?.blockRenderers);
    if (
      moduleValue === null
      || descriptorValue === null
      || typeof descriptorValue.targetKind !== "string"
      || typeof descriptorValue.formatId !== "string"
      || !Array.isArray(descriptorValue.functionIds)
      || renderersValue === null
      || Object.values(renderersValue).some((renderer) => typeof renderer !== "function")
      || (moduleValue.query !== undefined && (
        queryValue === null
        || typeof queryValue.defaultQuery !== "function"
        || typeof queryValue.queryCompletionFields !== "function"
      ))
    ) {
      throw new FormatFrontendError("invalidModule", "Invalid format frontend module");
    }
    const module = rawModule as FormatFrontendModule;
    const { descriptor } = module;
    const { targetKind, formatId, pluginId, providerId } = descriptor;
    if (typeof pluginId !== "string" || !/^[a-z][a-z0-9-]{0,63}$/.test(pluginId)
      || typeof providerId !== "string" || !/^[A-Za-z0-9][A-Za-z0-9._:-]{0,95}$/.test(providerId)
      || pluginIds.has(pluginId) || providerIds.has(providerId)) {
      throw new FormatFrontendError("invalidModule", "Invalid or duplicate compiled plugin identity");
    }
    pluginIds.add(pluginId);
    providerIds.add(providerId);
    if (!Array.isArray(descriptorValue.capabilities)
      || descriptorValue.capabilities.some(name => !PLUGIN_CAPABILITY_NAMES.includes(name))
      || !moduleValue.pluginContributions) {
      throw new FormatFrontendError("invalidModule", "Plugin capability implementation is missing");
    }
    const capabilities = descriptor.capabilities;
    const builtTargetKind = targetKindOfFormat(formatId);
    if (builtTargetKind !== undefined && builtTargetKind !== targetKind) {
      throw new FormatFrontendError(
        "frontendOwnerMismatch",
        `${targetKind} module must present the ${formatId} target ${builtTargetKind}`,
      );
    }
    const functionIds: FormatFunctionId[] = [];
    for (const candidate of descriptorValue.functionIds as readonly unknown[]) {
      if (!isKnownFormatFunctionId(candidate)) {
        throw new FormatFrontendError(
          "unknownFunction",
          `Frontend module owns unknown function ${String(candidate)}`,
        );
      }
      if (functionIds.includes(candidate)) {
        throw new FormatFrontendError(
          "duplicateFunctionOwner",
          `Function ${candidate} has more than one frontend owner`,
        );
      }
      if (formatIdOfFunction(candidate) !== formatId) {
        throw new FormatFrontendError(
          "frontendOwnerMismatch",
          `Function ${candidate} belongs to another format, not ${formatId}`,
        );
      }
      functionIds.push(candidate);
    }
    const manifest = selectedManifestForPlugin(pluginId);
    if (manifest !== undefined && (manifest.providerId !== providerId
      || manifest.formatId !== formatId || manifest.targetKind !== targetKind)) {
      throw new FormatFrontendError(
        "frontendOwnerMismatch",
        `Plugin ${pluginId} disagrees with its manifest identity`,
      );
    }
    const compiled = manifest === undefined
      ? null : pluginDeclaration(manifest, BUILD_QUERY, BUILD_GENERATE);
    if ((compiled !== null && (!sameSet(functionIds, compiled.functionIds)
        || !sameSet(capabilities, compiled.capabilities)))
      || !followsCapabilityRules(formatId, capabilities, functionIds)) {
      throw new FormatFrontendError(
        "incompleteModuleOwnership",
        `${targetKind} module must declare exactly the manifest Functions of its capabilities`,
      );
    }
    const queryFunctionId = capabilities.includes("query")
      ? functionIds.find((id) => formatFunctionBuildGroup(id) === "query")
      : undefined;
    if (descriptor.queryFunctionId !== queryFunctionId) {
      throw new FormatFrontendError(
        "invalidModule",
        `${targetKind} must declare ${String(queryFunctionId)} as its Query function`,
      );
    }
    // Identity and Function ownership are settled; now the implementation.
    validatePluginCapabilities(capabilities, module.pluginContributions, formatId);
    if (capabilities.includes("query") !== (module.query !== undefined)) {
      throw new FormatFrontendError("invalidModule", `${targetKind} Query defaults disagree with its declaration`);
    }
    if (Object.keys(module.blockRenderers).some((kind) => !kind.startsWith(`${formatId}.`))) {
      throw new FormatFrontendError("invalidModule", `${targetKind} renders another format's block kinds`);
    }
    if (!functionIds.includes(`${formatId}.open` as FormatFunctionId)) {
      throw new FormatFrontendError("incompleteModuleOwnership", `${targetKind} module declares no Open`);
    }
    const validated: FormatFrontendModule = Object.freeze({
      descriptor: Object.freeze({
        targetKind,
        formatId,
        pluginId,
        providerId,
        capabilities: Object.freeze([...capabilities]),
        functionIds: Object.freeze([...functionIds]),
        ...(queryFunctionId === undefined ? {} : { queryFunctionId }),
      }),
      pluginContributions: module.pluginContributions,
      blockRenderers: module.blockRenderers,
      ...(module.query === undefined ? {} : { query: module.query }),
    });
    byTarget.set(targetKind, [...(byTarget.get(targetKind) ?? []), validated]);
  }
  return byTarget;
}

/**
 * The plugins directory admission compares Worker entries with: every
 * selected manifest, plus any compiled module without one (test fixtures).
 */
export function directoryAdmissionPlugins(
  modules?: readonly FormatFrontendModule[] | FormatFrontendModuleMap,
): readonly DirectoryAdmissionPlugin[] {
  if (modules === undefined) return SELECTED_ADMISSION_PLUGINS;
  const list = isModuleMap(modules) ? [...modules.values()].flat() : modules;
  const known = new Set(SELECTED_ADMISSION_PLUGINS.map((plugin) => plugin.pluginId));
  return Object.freeze([
    ...SELECTED_ADMISSION_PLUGINS,
    ...list.filter((module) => !known.has(module.descriptor.pluginId)).map(({ descriptor }) => Object.freeze({
      pluginId: descriptor.pluginId,
      providerId: descriptor.providerId,
      formatId: descriptor.formatId,
      functionIds: descriptor.functionIds,
    })),
  ]);
}

interface ModuleSelection {
  readonly module: FormatFrontendModule | undefined;
  /** Why no module was selected, for the presentation of an unselected default. */
  readonly unselected: "pluginDefaultsUnresolved" | "pluginDefaultNotSelected" | null;
}

/**
 * The presentation owner of one target, with no runtime discovery. A producer
 * selects exactly its own compiled module. Without one, a single compiled
 * module presents the target; several defer to the format's settings default.
 */
function selectFrontendModule(
  modules: FormatFrontendModuleMap,
  targetKind: TargetKind,
  provider: FormatProviderSelection | null,
  defaults: PluginDefaults | undefined,
): ModuleSelection {
  const candidates = modules.get(targetKind) ?? [];
  if (provider !== null) {
    const matched = candidates.filter((module) => module.descriptor.providerId === provider.workerGroupId);
    return matched.length === 1
      ? { module: matched[0], unselected: null }
      : { module: undefined, unselected: "pluginDefaultNotSelected" };
  }
  if (candidates.length === 1) return { module: candidates[0], unselected: null };
  const formatId = candidates[0]?.descriptor.formatId ?? formatIdOfTargetKind(targetKind);
  const preferred = formatId === undefined ? undefined : defaults?.[formatId];
  if (preferred === null) return { module: undefined, unselected: "pluginDefaultsUnresolved" };
  const module = preferred === undefined
    ? undefined : candidates.find((candidate) => candidate.descriptor.pluginId === preferred);
  return module === undefined
    ? { module: undefined, unselected: "pluginDefaultNotSelected" }
    : { module, unselected: null };
}

/**
 * The selected presentation owner for one target; no runtime discovery occurs.
 * Pass the Session's producer whenever one exists: with several compiled
 * plugins for one target only the producer may read its own Open evidence and
 * routes, and no plugin is chosen on its behalf. `modules` replaces the
 * bundled registry in tests.
 */
export function bundledFormatFrontendModule(
  targetKind: TargetKind,
  provider?: FormatProviderSelection,
  modules?: readonly FormatFrontendModule[],
): FormatFrontendModule {
  const { module } = selectFrontendModule(moduleMap(modules), targetKind, provider ?? null, undefined);
  if (!module) {
    throw new FormatFrontendError(
      "incompleteModuleOwnership",
      `No selected frontend module presents ${targetKind}`,
    );
  }
  return module;
}

let bundledModuleMap: FormatFrontendModuleMap | null = null;

function isModuleMap(
  modules: readonly FormatFrontendModule[] | FormatFrontendModuleMap,
): modules is FormatFrontendModuleMap {
  return modules instanceof Map;
}

function moduleMap(modules?: readonly FormatFrontendModule[] | FormatFrontendModuleMap): FormatFrontendModuleMap {
  if (modules === undefined) {
    bundledModuleMap ??= validateFormatFrontendRegistry();
    return bundledModuleMap;
  }
  return isModuleMap(modules) ? modules : validateFormatFrontendRegistry(modules);
}

export interface FormatCapabilityInputs {
  readonly defaultPlugins?: PluginDefaults;
  readonly phase: FormatCapabilityPhase;
  readonly admitted: AdmittedCapabilityDirectory | null;
  readonly fault: { readonly code: string } | null;
}

const REQUESTABLE_STATUSES = new Set<WorkerAvailabilityStatus>([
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
      candidate.providerId === provider.workerGroupId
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
      epochReference: worker.entry.epochReference ?? null,
    }),
    worker,
  };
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

  private selection(targetKind: TargetKind): ModuleSelection {
    return selectFrontendModule(this.#modules, targetKind, this.#provider, this.#inputs.defaultPlugins);
  }

  /** New requests go to the selected module's own provider; a Session keeps its producer. */
  private selectedProvider(module: FormatFrontendModule | undefined): FormatProviderSelection | null {
    if (this.#provider !== null) return this.#provider;
    return module ? { workerGroupId: module.descriptor.providerId } : null;
  }

  frontendModule(targetKind: TargetKind): FormatFrontendModule {
    const { module } = this.selection(targetKind);
    if (!module) throw new FormatFrontendError("incompleteModuleOwnership", `No compiled plugin presents ${targetKind} for this provider`);
    return module;
  }

  providerModule(workerGroupId: string): FormatFrontendModule | null {
    for (const modules of this.#modules.values()) {
      const module = modules.find((candidate) => candidate.descriptor.providerId === workerGroupId);
      if (module) return module;
    }
    return null;
  }

  capability(functionId: FormatFunctionId): FormatCapabilityProjection {
    const cached = this.#cache.get(functionId);
    if (cached !== undefined) return cached;
    const owner = isKnownFormatFunctionId(functionId) ? ownerTargetKindOfFunction(functionId) : undefined;
    if (owner === undefined) {
      throw new FormatFrontendError(
        "unknownFunction",
        `Unknown format function ${String(functionId)}`,
      );
    }
    const { module, unselected } = this.selection(owner);
    const declared = module?.descriptor.functionIds.includes(functionId);
    const { callability, worker } = declared
      ? deriveCallability(this.#inputs, functionId, this.selectedProvider(module))
      : {
          callability: unavailable("notDeclared", null, module ? "pluginCapabilityNotProvided" : unselected),
          worker: null,
        };
    const projection: FormatCapabilityProjection = Object.freeze({
      functionId,
      owner,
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

  /** A target kind some compiled module presents; routes are validated before use. */
  private presentedTargetKind(value: unknown): TargetKind | undefined {
    return [...this.#modules.keys()].find((targetKind) => targetKind === value);
  }

  /**
   * Every File Route is a page of its Session's document, owned by the
   * producer's Open: the Session exists, and the page's own operation meets
   * its Host checks when it is projected.
   */
  projectRoute(route: FileRoute): FormatFrontendRouteProjection {
    const requested = objectRecord(route)?.kind;
    const targetKind = this.presentedTargetKind(requested);
    const module = targetKind === undefined ? undefined : this.selection(targetKind).module;
    const open = module === undefined ? undefined
      : module.descriptor.functionIds.find((id) => id === `${module.descriptor.formatId}.open`);
    if (module === undefined || targetKind === undefined || open === undefined) {
      throw new FormatFrontendError(
        "unsupportedTargetKind",
        `No frontend module for ${String(requested)}`,
      );
    }
    return freezeRouteProjection(targetKind, projectedFunction(this, open));
  }

  projectQuery(targetKind: TargetKind) {
    const { module } = this.selection(targetKind);
    if (module === undefined) {
      throw new FormatFrontendError(
        "unsupportedTargetKind",
        `No frontend module for ${String(targetKind)}`,
      );
    }
    return projectFormatNativeAction(this, targetKind, "query", module.descriptor.queryFunctionId ?? null);
  }

  projectGeneration(targetKind: TargetKind) {
    const { module } = this.selection(targetKind);
    if (!module) {
      // An unresolved or unselected default still names the format's writer,
      // so the Generator can explain why it is unavailable.
      const formatId = formatIdOfTargetKind(targetKind);
      const writer = formatId === undefined ? null : formatFunctionId(formatId, "generate");
      if (writer === null) {
        throw new FormatFrontendError("unsupportedTargetKind", `No frontend module for ${targetKind}`);
      }
      return projectFormatNativeAction(this, targetKind, "generate", writer);
    }
    const writers = module.descriptor.functionIds.filter(id => formatFunctionBuildGroup(id) === "generate");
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
): FormatCapabilities {
  const map = moduleMap(modules);
  const admitted = admitFormatCapabilityDirectory(
    decodeFormatCapabilityDirectory(wire),
    directoryAdmissionPlugins(modules === undefined ? undefined : map),
  );
  return createFormatCapabilities({ phase: "synced", admitted, fault: null }, map);
}

export interface ReducedFormatFrontendSelection {
  /** Functions the ready test Workers declare; omitted known IDs are undeclared. */
  readonly declared?: readonly string[];
  /** Replacement modules by target kind; the bundled module fills every other target. */
  readonly modules?: readonly FormatFrontendModule[];
  readonly workerStatus?: WorkerAvailabilityStatus;
}

export const TEST_WORKER_ENTRY_REFERENCE = "worker-entry-test";
export const TEST_WORKER_EPOCH_REFERENCE = "worker-entry-test:1";

/**
 * One test Worker per compiled plugin, each declaring the part of `declared`
 * its plugin owns; intended for focused matrices. The first plugin's Worker
 * carries the fixed test references.
 */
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
  const missing = missingFunctionPrerequisite(ids);
  if (missing !== null) {
    throw new FormatFrontendError(
      "unknownFunctionDependency",
      `Declared functions require undeclared ${missing}`,
    );
  }
  const merged = modules === undefined
    ? BUNDLED_FORMAT_FRONTEND_MODULES
    : [
        ...modules,
        ...BUNDLED_FORMAT_FRONTEND_MODULES.filter((bundled) => (
          !modules.some((module) => module.descriptor.targetKind === bundled.descriptor.targetKind)
        )),
      ];
  const map = moduleMap(modules === undefined ? undefined : merged);
  const verified = workerStatus === "ready" || workerStatus === "starting" || workerStatus === "stopping";
  const workers = [...map.values()].flat().map((module, index) => {
    const own = ids.filter((id) => module.descriptor.functionIds.includes(id));
    const entryReference = index === 0 ? TEST_WORKER_ENTRY_REFERENCE : `${TEST_WORKER_ENTRY_REFERENCE}-${index}`;
    return {
      entryReference,
      entryId: `plugin-${module.descriptor.pluginId}`,
      pluginId: module.descriptor.pluginId,
      displayName: module.descriptor.pluginId,
      stateRevision: "1",
      status: workerStatus,
      recovery: workerStatus === "failed" ? "retryable" : "none",
      ...(workerStatus === "ready"
        ? { epochReference: index === 0 ? TEST_WORKER_EPOCH_REFERENCE : `${entryReference}:1` }
        : {}),
      expectedFunctionIds: own,
      ...(verified ? { verifiedWorkerGroupId: module.descriptor.providerId } : {}),
      verifiedFormatIds: verified ? [module.descriptor.formatId] : [],
      verifiedFunctionIds: verified ? own : [],
      diagnostics: workerStatus === "failed"
        ? [{ code: "workerLaunchFailed", subject: module.descriptor.pluginId }]
        : [],
    };
  });
  const wire = {
    schemaVersion: FORMAT_CAPABILITY_DIRECTORY_SCHEMA_VERSION,
    streamId: "availability-test",
    revision: "1",
    root: { status: "ready", diagnostics: [] },
    workers,
    implementations: [],
  };
  return createFormatCapabilitiesFromDirectory(wire, map);
}

/** Every selected Function declared by ready test Workers. */
export function createCompleteFormatFrontendsForTest(
  modules?: readonly FormatFrontendModule[],
): FormatCapabilities {
  return createReducedFormatFrontendsForTest({ declared: SELECTED_FORMAT_FUNCTION_IDS, modules });
}
