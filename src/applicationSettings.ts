import { invoke } from "@tauri-apps/api/core";
import {
  type EventCallback,
  type EventName,
  type UnlistenFn,
} from "@tauri-apps/api/event";
import { listenApplicationRealmEvent } from "./api/applicationRealmEvents";
import { isTauri } from "./api/realm";
import { validateWire } from "./api/wire";
import { SELECTED_PLUGIN_MANIFESTS } from "./buildSelection";
import { editableCopy, type Editable } from "./shared/editable";
import { refreshPolicyChanges } from "./refreshPolicy";
import type {
  ApplicationSettingsView,
  EngineOptionView,
  LocalPluginDefaultView,
  PreferenceMutationRequest,
  SettingsDomain,
  WorkerJobSettingDeclarationV1,
  WorkerJobSettingKindV1,
  WorkerJobSettingScopeV1,
  WorkerJobSettingUnitV1,
  WorkerJobSettingEffectV1,
  WorkerJobSettingsCatalogV1,
} from "./generated/wire/types";
import {
  validateApplicationSettingsView,
  validateLocalPluginDefaultView,
} from "./generated/wire/validators";

export type {
  AppearanceMode,
  ApplicationSettingsView,
  CodeTheme,
  EngineOptionDisposition,
  EngineOptionView as EngineOption,
  PreferenceMutationRequest as SettingsMutation,
  SettingsDomain,
  WorkerJobSettingConstraintV1 as WorkerJobSettingConstraint,
  WorkerJobSettingDeclarationV1 as WorkerJobSettingDeclaration,
  WorkerJobSettingEffectV1 as WorkerJobSettingEffect,
  WorkerJobSettingKindV1 as WorkerJobSettingKind,
  WorkerJobSettingScopeV1 as WorkerJobSettingScope,
  WorkerJobSettingsCatalogV1 as WorkerJobSettingsCatalog,
  WorkerJobSettingUnitV1 as WorkerJobSettingUnit,
} from "./generated/wire/types";

export const APPLICATION_SETTINGS_CHANGED_EVENT =
  "prisena://application-settings/changed";

/**
 * When a committed change becomes observable. `immediate` lands in every
 * Window on commit, `nextRun` at the next query Run, `nextOpen` at the next
 * Open Attempt. `nextLaunch` is frozen at process startup for every Window.
 */
export type EffectTimingClass =
  | "immediate"
  | "nextLaunch"
  | "nextOpenOrGenerate"
  | "nextRun"
  | "nextOpen"
  | "nextJob"
  | "nextAdmission"
  | "nextCall";

/**
 * One projected setting: the value in effect, whether stored, and its
 * default. Each instance the view carries is a generated type
 * (`Uint64Setting`, `BooleanSetting`, ...); this generic names their common
 * shape for the code that treats every setting alike.
 */
export interface SettingProjection<T> {
  readonly value: T;
  readonly modified: boolean;
  readonly default: T;
}

/**
 * What "Staged evidence" keeps beside one Run's full metrics budget, the
 * margin of `run-metrics-fit-staged-evidence` (ADR-0183): the 16 MiB a Run's
 * plan phases are held to, so a single Run at its full budget always fits.
 */
export const STAGED_EVIDENCE_HEADROOM_MIB = 16;

export const WORKER_JOB_SETTINGS_CATALOG: WorkerJobSettingsCatalogV1 = {
  schemaVersion: "prisena-worker-job-settings-catalog-v1",
  settings: [
    workerSetting("cancelDrainSeconds", "unsignedInteger", "seconds", "nextJob", ["allJobs"], 30, 1, 300),
    workerSetting("controlTimeoutSeconds", "unsignedInteger", "seconds", "nextCall", ["controlCalls"], 5, 1, 60),
    workerSetting("credentialWaitSeconds", "unsignedInteger", "seconds", "nextJob", ["allJobs"], 15, 1, 300),
    workerSetting("generateConcurrency", "unsignedInteger", "count", "nextAdmission", ["generateJobs"], 1, 1, 8),
    workerSetting("generateExecutionSeconds", "optionalUnsignedInteger", "seconds", "nextJob", ["generateJobs"], null, 1, 86400),
    workerSetting("liveReadConcurrency", "unsignedInteger", "count", "nextAdmission", ["liveReadJobs"], 2, 1, 32),
    workerSetting("openConcurrency", "unsignedInteger", "count", "nextAdmission", ["openJobs"], 2, 1, 16),
    workerSetting("queryConcurrency", "unsignedInteger", "count", "nextAdmission", ["queryJobs"], 1, 1, 16),
    workerSetting("queryExecutionSeconds", "optionalUnsignedInteger", "seconds", "nextJob", ["queryJobs"], null, 1, 86400),
    workerSetting("queryExecutionUnits", "optionalUnsignedInteger", "count", "nextAdmission", ["queryJobs"], null, 1, 256),
    workerSetting("queryMemoryMib", "optionalUnsignedInteger", "mib", "nextAdmission", ["queryJobs"], null, 256, 65536),
    workerSetting("queuedJobs", "unsignedInteger", "count", "nextAdmission", ["workerAdmission"], 64, 1, 1024),
    workerSetting("queuedJobsPerWindow", "unsignedInteger", "count", "nextAdmission", ["workerAdmission"], 32, 1, 1024),
    workerSetting("queuedParametersMib", "unsignedInteger", "mib", "nextAdmission", ["workerAdmission"], 64, 1, 512),
    workerSetting("resultBatchSummaries", "unsignedInteger", "count", "nextJob", ["queryJobs"], 64, 1, 4096),
    workerSetting("resultCellCharacters", "unsignedInteger", "characters", "nextJob", ["queryJobs"], 4096, 64, 65536),
    workerSetting("resultPayloadMib", "unsignedInteger", "mib", "nextJob", ["allJobs"], 8, 1, 64),
    workerSetting("resultRows", "unsignedInteger", "rows", "nextJob", ["queryJobs"], 500, 1, 100000),
    workerSetting("runMetricsMib", "unsignedInteger", "mib", "nextJob", ["queryJobs"], 64, 16, 512),
    workerSetting("stagedEvidenceMib", "unsignedInteger", "mib", "nextAdmission", ["queryJobs"], 256, 64, 2048),
    workerSetting("transferTimeoutSeconds", "unsignedInteger", "seconds", "nextCall", ["bulkCalls"], 30, 1, 300),
    workerSetting("unclaimedResultMib", "unsignedInteger", "mib", "nextAdmission", ["workerAdmission"], 64, 1, 1024),
    workerSetting("unclaimedResultSeconds", "unsignedInteger", "seconds", "nextJob", ["allJobs"], 600, 5, 86400),
    workerSetting("unclaimedResults", "unsignedInteger", "count", "nextAdmission", ["workerAdmission"], 64, 1, 1024),
  ],
  constraints: [
    {
      id: "queued-jobs-per-window-not-greater-than-worker",
      kind: "lessThanOrEqual",
      leftKey: "queuedJobsPerWindow",
      rightKey: "queuedJobs",
      margin: 0,
    },
    {
      id: "result-payload-fits-unclaimed-pool",
      kind: "lessThanOrEqual",
      leftKey: "resultPayloadMib",
      rightKey: "unclaimedResultMib",
      margin: 0,
    },
    {
      id: "run-metrics-fit-staged-evidence",
      kind: "lessThanOrEqual",
      leftKey: "runMetricsMib",
      rightKey: "stagedEvidenceMib",
      margin: STAGED_EVIDENCE_HEADROOM_MIB,
    },
  ],
};

function workerSetting(
  key: string,
  kind: WorkerJobSettingKindV1,
  unit: WorkerJobSettingUnitV1,
  effect: WorkerJobSettingEffectV1,
  scopes: WorkerJobSettingScopeV1[],
  defaultValue: number | null,
  minimum: number,
  maximum: number,
): WorkerJobSettingDeclarationV1 {
  return {
    key,
    kind,
    unit,
    effect,
    scopes,
    default: defaultValue,
    minimum,
    maximum,
  };
}

function validateDecodedWorkerJobs(workerJobs: ApplicationSettingsView["workerJobs"]): void {
  const values = workerJobs as unknown as Record<string, unknown>;
  for (const declaration of WORKER_JOB_SETTINGS_CATALOG.settings) {
    const projection = values[declaration.key] as SettingProjection<number | null>;
    if (projection.default !== declaration.default) {
      throw invalidSettings("workerJobProjectionInvalid");
    }
    const validValue = (candidate: number | null) =>
      candidate === null
        ? declaration.kind === "optionalUnsignedInteger"
        : candidate >= declaration.minimum && candidate <= declaration.maximum;
    if (
      !validValue(projection.value)
      || projection.modified === (projection.value === projection.default)
    ) {
      throw invalidSettings("workerJobProjectionInvalid");
    }
  }
  if (
    workerJobs.queuedJobsPerWindow.value > workerJobs.queuedJobs.value
    || workerJobs.resultPayloadMib.value > workerJobs.unclaimedResultMib.value
    || !runMetricsBudgetCoherent(workerJobs)
  ) {
    throw invalidSettings("workerJobProjectionIncoherent");
  }
}

/**
 * The metrics budget leaves Staged evidence its headroom (ADR-0183), or the
 * native view states the budget Runs use instead: a document saved under the
 * earlier rule may keep a budget at most the pool but past its headroom, and
 * then Runs use exactly the pool less that headroom.
 */
function runMetricsBudgetCoherent(workerJobs: ApplicationSettingsView["workerJobs"]): boolean {
  const budget = workerJobs.runMetricsMib.value;
  const pool = workerJobs.stagedEvidenceMib.value;
  const fits = budget + STAGED_EVIDENCE_HEADROOM_MIB <= pool;
  const inEffect = workerJobs.runMetricsMibInEffect;
  return inEffect === null
    ? fits
    : !fits && budget <= pool && inEffect === pool - STAGED_EVIDENCE_HEADROOM_MIB;
}

/** One Query switch a selected plugin declares (`querySettings`). */
export type DeclaredQuerySetting = (typeof SELECTED_PLUGIN_MANIFESTS)[number]["querySettings"][number];

/** The switches the selected plugins declare, each key once, in `open.order`. */
export function declaredQuerySettings(): readonly DeclaredQuerySetting[] {
  const settings = new Map<string, DeclaredQuerySetting>();
  for (const manifest of SELECTED_PLUGIN_MANIFESTS) {
    for (const setting of manifest.querySettings) {
      if (!settings.has(setting.key)) settings.set(setting.key, setting);
    }
  }
  return [...settings.values()];
}

function declaredQuerySetting(key: string): DeclaredQuerySetting | undefined {
  return declaredQuerySettings().find((setting) => setting.key === key);
}

/**
 * A plugin switch as the surface presents it: the stored value, else the
 * default its declaration states, which the Host's view does not carry.
 */
export function pluginQuerySettingProjection(
  view: ApplicationSettingsView,
  setting: Pick<DeclaredQuerySetting, "key" | "default">,
): SettingProjection<boolean> {
  const stored = view.queryEngine.pluginSettings[setting.key];
  return { value: stored ?? setting.default, modified: stored !== undefined, default: setting.default };
}

/**
 * Each built format's registered whole-plugin default, as the Host registers
 * it: the format's selected plugin with the lowest `open.order`.
 */
function registeredPluginDefaults(): ApplicationSettingsView["pluginDefaults"] {
  const defaults: Record<string, SettingProjection<string>> = {};
  for (const manifest of SELECTED_PLUGIN_MANIFESTS) {
    defaults[manifest.formatId] ??= projection<string>(manifest.id);
  }
  return defaults;
}

export const DEFAULT_SETTINGS_VIEW: ApplicationSettingsView = {
  pluginDefaults: registeredPluginDefaults(),
  documentRevision: 0,
  appearance: {
    mode: { value: "system", modified: false, default: "system" },
    codeTheme: { value: "workbench", modified: false, default: "workbench" },
    highRefreshRate: { value: false, modified: false, default: false },
    highRefreshRateApplication: "unavailable",
    highRefreshRateApplicationSequence: 0,
  },
  queryEngine: {
    memoryLimitMib: { value: null, modified: false, default: null },
    diskSpill: { value: true, modified: false, default: true },
    targetPartitions: { value: 0, modified: false, default: 0 },
    executorThreads: { value: 1, modified: false, default: 1 },
    batchSize: { value: 8192, modified: false, default: 8192 },
    pluginSettings: {},
  },
  openBudget: {
    sessionRetainedMib: { value: 256, modified: false, default: 256 },
    processRetainedMib: { value: 1024, modified: false, default: 1024 },
    processSessions: { value: 32, modified: false, default: 32 },
    openDeadlineSeconds: { value: 60, modified: false, default: 60 },
  },
  evidence: {
    windowRows: { value: 50, modified: false, default: 50 },
  },
  workerJobs: {
    catalog: structuredClone(WORKER_JOB_SETTINGS_CATALOG),
    application: {
      catalogState: "verified",
      policyState: "applied",
      appliedDocumentRevision: 0,
      constraint: null,
    },
    openConcurrency: projection(2),
    queryConcurrency: projection(1),
    generateConcurrency: projection(1),
    liveReadConcurrency: projection(2),
    queuedJobs: projection(64),
    queuedJobsPerWindow: projection(32),
    queuedParametersMib: projection(64),
    controlTimeoutSeconds: projection(5),
    transferTimeoutSeconds: projection(30),
    credentialWaitSeconds: projection(15),
    cancelDrainSeconds: projection(30),
    queryMemoryMib: projection(null),
    queryExecutionUnits: projection(null),
    queryResources: [],
    queryExecutionSeconds: projection(null),
    generateExecutionSeconds: projection(null),
    resultRows: projection(500),
    resultBatchSummaries: projection(64),
    resultCellCharacters: projection(4096),
    resultPayloadMib: projection(8),
    runMetricsMib: projection(64),
    runMetricsMibInEffect: null,
    stagedEvidenceMib: projection(256),
    unclaimedResultSeconds: projection(600),
    unclaimedResults: projection(64),
    unclaimedResultMib: projection(64),
  },
};

function projection<T>(value: T): SettingProjection<T> {
  return { value, modified: false, default: value };
}

export async function readEngineOptions(): Promise<readonly EngineOptionView[]> {
  if (!isTauri()) return BROWSER_MOCK_ENGINE_OPTIONS;
  return invoke<EngineOptionView[]>("read_engine_options");
}

// A representative slice of the pinned engine's inventory, carrying the same
// shape and the engine's own wording. It is never evidence that the native
// inventory matches.
const BROWSER_MOCK_ENGINE_OPTIONS: readonly EngineOptionView[] = [
  {
    key: "datafusion.catalog.information_schema",
    value: "true",
    description:
      "Should DataFusion provide access to `information_schema` virtual tables for displaying schema information",
    disposition: "notConsulted",
  },
  {
    key: "datafusion.execution.batch_size",
    value: "8192",
    description:
      "Default batch size while creating new batches, it's especially useful for buffer-in-memory batches since creating tiny batches would result in too much metadata memory consumption",
    disposition: "editable",
  },
  {
    key: "datafusion.execution.enable_recursive_ctes",
    value: "false",
    description: "Should DataFusion support recursive CTEs",
    disposition: "fixedPolicy",
  },
  {
    key: "datafusion.execution.parquet.pushdown_filters",
    value: "false",
    description:
      "(reading) If true, filter expressions are be applied during the parquet decoding operation to reduce the number of rows decoded",
    disposition: "editable",
  },
  {
    key: "datafusion.execution.parquet.compression",
    value: "zstd(3)",
    description: "(writing) Sets default parquet compression codec",
    disposition: "unreachableUnderGuard",
  },
  {
    key: "datafusion.execution.target_partitions",
    value: "10",
    description:
      "Number of partitions for query execution. Increasing partitions can increase concurrency",
    disposition: "editable",
  },
  {
    key: "datafusion.optimizer.skip_failed_rules",
    value: "false",
    description:
      "When set to true, the logical plan optimizer will produce warning messages if any optimization rules produce errors and then proceed to the next rule",
    disposition: "correctnessHazard",
  },
  {
    key: "datafusion.sql_parser.dialect",
    value: "generic",
    description: "Configure the SQL dialect used by DataFusion's parser",
    disposition: "correctnessHazard",
  },
];

/**
 * A native rejection the settings surface must present rather than swallow. A
 * stale revision is recoverable by refetching; an invalid value is not.
 */
export class SettingsMutationError extends Error {
  readonly stale: boolean;

  constructor(message: string, stale: boolean) {
    super(message);
    this.name = "SettingsMutationError";
    this.stale = stale;
  }
}

/**
 * One native settings view: the generated validator, then what its schema
 * cannot state — the offline Worker Job catalog this build compiled, each
 * Worker Job setting inside its declared range with a coherent `modified`
 * flag, the application state of the Job policy, and each plugin default's
 * format and plugin identities.
 */
export function decodeApplicationSettingsView(value: unknown): ApplicationSettingsView {
  let view: ApplicationSettingsView;
  try {
    view = validateWire(value, validateApplicationSettingsView, "Application settings");
  } catch {
    throw invalidSettings("applicationSettingsInvalid");
  }
  if (!sameJsonValue(view.workerJobs.catalog, WORKER_JOB_SETTINGS_CATALOG)) {
    throw invalidSettings("workerJobCatalogMismatch");
  }
  checkWorkerJobApplication(view.workerJobs.application, view.documentRevision);
  for (const [formatId, setting] of Object.entries(view.pluginDefaults)) {
    decodeFormatId(formatId);
    decodePluginId(setting.value);
    decodePluginId(setting.default);
  }
  validateDecodedWorkerJobs(view.workerJobs);
  checkWorkerQueryResources(view);
  const highRefreshRate = view.appearance.highRefreshRate;
  if (highRefreshRate.default !== false || highRefreshRate.modified !== highRefreshRate.value) {
    throw invalidSettings("highRefreshRateProjectionInvalid");
  }
  return view;
}

function checkWorkerQueryResources(view: ApplicationSettingsView): void {
  const producers = new Set<string>();
  const revision = (value: string): number | null => {
    if (!/^settings-(0|[1-9][0-9]*)$/.test(value)) return null;
    const result = Number(value.slice("settings-".length));
    return Number.isSafeInteger(result) ? result : null;
  };
  for (const reading of view.workerJobs.queryResources) {
    const producer = JSON.stringify([reading.worker.workerGroupId, reading.worker.entryReference, reading.worker.epochReference]);
    if (producers.has(producer)) throw invalidSettings("workerQueryResourcesInvalid");
    producers.add(producer);
    if (reading.status === null) {
      if (reading.readDocumentRevision !== null) throw invalidSettings("workerQueryResourcesInvalid");
      continue;
    }
    const status = reading.status;
    const changed = status.targetMemoryMib !== status.effectiveMemoryMib
      || status.targetExecutionUnits !== status.effectiveExecutionUnits;
    const effective = revision(status.effectiveRevision);
    const memoryValid = (value: number | null) => value === null
      || (Number.isInteger(value) && value >= 256 && value <= 65536);
    const unitsValid = (value: number | null) => value === null
      || (Number.isInteger(value) && value >= 1 && value <= 256);
    if (reading.readDocumentRevision !== view.documentRevision
      || revision(status.targetRevision) !== view.documentRevision
      || effective === null || effective > view.documentRevision
      || status.targetMemoryMib !== view.workerJobs.queryMemoryMib.value
      || status.targetExecutionUnits !== view.workerJobs.queryExecutionUnits.value
      || !memoryValid(status.effectiveMemoryMib) || !unitsValid(status.effectiveExecutionUnits)
      || status.executionUnitsInUse > 256
      || (status.effectiveExecutionUnits !== null && status.executionUnitsInUse > status.effectiveExecutionUnits)
      || status.drainingQueries > 1024 || changed !== (status.drainingQueries > 0)
      || (!changed && status.effectiveRevision !== status.targetRevision)
      || status.readingSequence < 1 || status.accountingFault
      || status.memoryPeakBytes < status.memoryReservedBytes
      || status.overcommitted !== (status.effectiveMemoryMib !== null
        && status.memoryReservedBytes > status.effectiveMemoryMib * 1024 * 1024)) {
      throw invalidSettings("workerQueryResourcesInvalid");
    }
  }
}

function checkWorkerJobApplication(
  application: ApplicationSettingsView["workerJobs"]["application"],
  documentRevision: number,
): void {
  const { catalogState, policyState, appliedDocumentRevision, constraint } = application;
  const coherent = policyState === "applied"
    ? catalogState === "verified"
      && appliedDocumentRevision === documentRevision
      && constraint === null
    : policyState === "pending"
      ? catalogState === "verified"
        && (appliedDocumentRevision === null || appliedDocumentRevision <= documentRevision)
        && constraint !== null
      : catalogState === "unresolved"
        && appliedDocumentRevision === null
        && constraint === "catalogUnresolved";
  if (!coherent) throw invalidSettings("workerJobApplicationInvalid");
}

function sameJsonValue(left: unknown, right: unknown): boolean {
  if (left === right) return true;
  if (Array.isArray(left) || Array.isArray(right)) {
    return Array.isArray(left)
      && Array.isArray(right)
      && left.length === right.length
      && left.every((value, index) => sameJsonValue(value, right[index]));
  }
  if (!left || !right || typeof left !== "object" || typeof right !== "object") {
    return false;
  }
  const leftRecord = left as Record<string, unknown>;
  const rightRecord = right as Record<string, unknown>;
  const leftKeys = Object.keys(leftRecord).sort();
  const rightKeys = Object.keys(rightRecord).sort();
  return leftKeys.length === rightKeys.length
    && leftKeys.every((key, index) =>
      key === rightKeys[index] && sameJsonValue(leftRecord[key], rightRecord[key]));
}

function invalidSettings(code: string): SettingsMutationError {
  return new SettingsMutationError(code, false);
}

// The Browser Mock keeps the same read/mutate/broadcast contract in memory so
// the surface can be exercised without the native document. It is never
// evidence that native integration works.
let mockView: ApplicationSettingsView = cloneView(DEFAULT_SETTINGS_VIEW);
const mockSubscribers = new Set<(view: ApplicationSettingsView) => void>();

export function resetBrowserMockSettings(): void {
  mockView = cloneView(DEFAULT_SETTINGS_VIEW);
  refreshPolicyChanges.reset();
}

function observedSettings(view: ApplicationSettingsView): ApplicationSettingsView {
  refreshPolicyChanges.observe(view);
  return view;
}

export async function readApplicationSettings(): Promise<ApplicationSettingsView> {
  if (!isTauri()) return observedSettings(cloneView(mockView));
  return observedSettings(decodeApplicationSettingsView(await invoke<unknown>("read_application_settings")));
}

/**
 * Narrow read-only fallback for local work in a second application process,
 * keyed like the full view's `pluginDefaults`: the frontend's reading of the
 * native `LocalPluginDefaultView`, one effective plugin per described format.
 */
export interface LocalPluginDefaults {
  documentRevision: number;
  pluginDefaults: Readonly<Record<string, string>>;
}

export async function readLocalPluginDefault(): Promise<LocalPluginDefaults> {
  if (!isTauri()) return {
    documentRevision: mockView.documentRevision,
    pluginDefaults: Object.fromEntries(
      Object.entries(mockView.pluginDefaults).map(([formatId, setting]) => [formatId, setting.value]),
    ),
  };
  let view: LocalPluginDefaultView;
  try {
    view = validateWire(await invoke<unknown>("read_local_plugin_default"), validateLocalPluginDefaultView,
      "Local plugin default");
  } catch {
    throw invalidSettings("applicationSettingsInvalid");
  }
  return {
    documentRevision: view.documentRevision,
    pluginDefaults: Object.fromEntries(
      Object.entries(view.pluginDefaults).map(([formatId, pluginId]) => [decodeFormatId(formatId), decodePluginId(pluginId)]),
    ),
  };
}

export async function applyApplicationSettingsMutation(
  expectedDocumentRevision: number,
  mutation: PreferenceMutationRequest,
): Promise<ApplicationSettingsView> {
  if (!isTauri()) {
    return applyMockMutation(expectedDocumentRevision, mutation);
  }
  try {
    const view = await invoke<unknown>(
      "apply_application_settings_mutation",
      { expectedDocumentRevision, mutation },
    );
    return observedSettings(decodeApplicationSettingsView(view));
  } catch (error) {
    const message = typeof error === "string" ? error : String(error);
    throw new SettingsMutationError(message, message.includes("stale"));
  }
}

export type ApplicationSettingsListen = (
  event: EventName,
  handler: EventCallback<unknown>,
) => Promise<UnlistenFn>;

/**
 * Subscribes to the committed settings state the Application Registry routes to
 * every Window. Each Window applies it by the setting's Effect Timing Class.
 */
export async function connectApplicationSettingsChanges(
  onChanged: (view: ApplicationSettingsView) => void,
  listenForEvent?: ApplicationSettingsListen,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    mockSubscribers.add(onChanged);
    return () => {
      mockSubscribers.delete(onChanged);
    };
  }
  const receive = (payload: unknown) => {
    if (!payload || typeof payload !== "object") return;
    const documentRevision = Reflect.get(payload, "documentRevision");
    if (!Number.isSafeInteger(documentRevision) || documentRevision < 0) return;
    try {
      onChanged(observedSettings(decodeApplicationSettingsView(payload)));
    } catch {
      return;
    }
  };
  return listenForEvent
    ? listenForEvent(APPLICATION_SETTINGS_CHANGED_EVENT, event => receive(event.payload))
    : listenApplicationRealmEvent(APPLICATION_SETTINGS_CHANGED_EVENT, receive);
}

/** The mock's own editable copy of a view. */
function cloneView(view: ApplicationSettingsView): Editable<ApplicationSettingsView> {
  return editableCopy(view);
}

function applyMockMutation(
  expectedDocumentRevision: number,
  mutation: PreferenceMutationRequest,
): Promise<ApplicationSettingsView> {
  if (expectedDocumentRevision !== mockView.documentRevision) {
    return Promise.reject(
      new SettingsMutationError("staleDocumentRevision", true),
    );
  }

  const next = cloneView(mockView);
  let changed = false;

  if (mutation.kind === "resetDomain") {
    const sections = mutation.domain === "openBudget"
      ? [next.openBudget, next.workerJobs]
      : [next[mutation.domain]];
    for (const section of sections) {
      for (const candidate of Object.values(section)) {
        if (!isSettingProjection(candidate) || !candidate.modified) continue;
        candidate.value = candidate.default;
        candidate.modified = false;
        changed = true;
      }
    }
    if (mutation.domain === "queryEngine" && Object.keys(next.queryEngine.pluginSettings).length > 0) {
      next.queryEngine.pluginSettings = {};
      changed = true;
    }
  } else if (mutation.kind === "setPluginQuerySetting") {
    // The native rule: only a switch a selected plugin declares, and its
    // declared default is the absent key.
    const declared = declaredQuerySetting(mutation.key);
    if (declared === undefined) {
      return Promise.reject(new SettingsMutationError("queryEngineSettingUnknown", false));
    }
    const settings = { ...next.queryEngine.pluginSettings };
    if (mutation.value === null || mutation.value === declared.default) delete settings[mutation.key];
    else settings[mutation.key] = mutation.value;
    changed = settings[mutation.key] !== next.queryEngine.pluginSettings[mutation.key];
    next.queryEngine.pluginSettings = settings;
  } else if (mutation.kind === "setPluginDefault") {
    // Keyed by format: only a format the view presents has a default to set.
    const projection = next.pluginDefaults[mutation.formatId];
    if (projection === undefined) {
      return Promise.reject(new SettingsMutationError("outOfRange:pluginDefaults", false));
    }
    if (mutation.value !== null) {
      try { decodePluginId(mutation.value); } catch {
        return Promise.reject(new SettingsMutationError("outOfRange:pluginDefaults", false));
      }
    }
    // The native write rule: the registered default is not stored.
    const resolved = mutation.value ?? projection.default;
    const modified = resolved !== projection.default;
    changed = projection.value !== resolved || projection.modified !== modified;
    projection.value = resolved;
    projection.modified = modified;
  } else {
    const target = MOCK_MUTATION_TARGETS[mutation.kind];
    const domain = next[target.section] as unknown as Record<
      string,
      Editable<SettingProjection<unknown>>
    >;
    const projection = domain[target.field]!;
    const validation = validateMockValue(mutation, next);
    if (validation) {
      return Promise.reject(new SettingsMutationError(validation, false));
    }
    // The native write rule: a value equal to the default unsets the field.
    const resolved = mutation.value === null ? projection.default : mutation.value;
    const modified = mutation.value !== null && mutation.value !== projection.default;
    changed = projection.value !== resolved || projection.modified !== modified;
    projection.value = resolved;
    projection.modified = modified;
  }

  if (changed) {
    next.documentRevision += 1;
    next.workerJobs.application.appliedDocumentRevision = next.documentRevision;
  }
  mockView = next;
  const published = observedSettings(cloneView(next));
  for (const subscriber of mockSubscribers) subscriber(cloneView(next));
  return Promise.resolve(published);
}

function isSettingProjection(value: unknown): value is Editable<SettingProjection<unknown>> {
  return Boolean(value && typeof value === "object" && "modified" in value && "default" in value);
}

const MOCK_MUTATION_TARGETS: Record<
  Exclude<PreferenceMutationRequest["kind"], "resetDomain" | "setPluginDefault" | "setPluginQuerySetting">,
  {
    domain: SettingsDomain;
    section: "appearance" | "queryEngine" | "openBudget" | "evidence" | "workerJobs";
    field: string;
  }
> = {
  setAppearanceMode: { domain: "appearance", section: "appearance", field: "mode" },
  setCodeTheme: { domain: "appearance", section: "appearance", field: "codeTheme" },
  setHighRefreshRate: { domain: "appearance", section: "appearance", field: "highRefreshRate" },
  setMemoryLimitMib: { domain: "queryEngine", section: "queryEngine", field: "memoryLimitMib" },
  setDiskSpill: { domain: "queryEngine", section: "queryEngine", field: "diskSpill" },
  setExecutorThreads: { domain: "queryEngine", section: "queryEngine", field: "executorThreads" },
  setTargetPartitions: { domain: "queryEngine", section: "queryEngine", field: "targetPartitions" },
  setBatchSize: { domain: "queryEngine", section: "queryEngine", field: "batchSize" },
  setSessionRetainedMib: { domain: "openBudget", section: "openBudget", field: "sessionRetainedMib" },
  setProcessRetainedMib: { domain: "openBudget", section: "openBudget", field: "processRetainedMib" },
  setProcessSessions: { domain: "openBudget", section: "openBudget", field: "processSessions" },
  setOpenDeadlineSeconds: { domain: "openBudget", section: "openBudget", field: "openDeadlineSeconds" },
  setEvidenceWindowRows: { domain: "evidence", section: "evidence", field: "windowRows" },
  setWorkerOpenConcurrency: workerTarget("openConcurrency"),
  setWorkerQueryConcurrency: workerTarget("queryConcurrency"),
  setWorkerGenerateConcurrency: workerTarget("generateConcurrency"),
  setWorkerLiveReadConcurrency: workerTarget("liveReadConcurrency"),
  setWorkerQueuedJobs: workerTarget("queuedJobs"),
  setWorkerQueuedJobsPerWindow: workerTarget("queuedJobsPerWindow"),
  setWorkerQueuedParametersMib: workerTarget("queuedParametersMib"),
  setWorkerControlTimeoutSeconds: workerTarget("controlTimeoutSeconds"),
  setWorkerTransferTimeoutSeconds: workerTarget("transferTimeoutSeconds"),
  setWorkerCredentialWaitSeconds: workerTarget("credentialWaitSeconds"),
  setWorkerCancelDrainSeconds: workerTarget("cancelDrainSeconds"),
  setWorkerQueryMemoryMib: workerTarget("queryMemoryMib"),
  setWorkerQueryExecutionUnits: workerTarget("queryExecutionUnits"),
  setWorkerQueryExecutionSeconds: workerTarget("queryExecutionSeconds"),
  setWorkerGenerateExecutionSeconds: workerTarget("generateExecutionSeconds"),
  setWorkerResultRows: workerTarget("resultRows"),
  setWorkerResultBatchSummaries: workerTarget("resultBatchSummaries"),
  setWorkerResultCellCharacters: workerTarget("resultCellCharacters"),
  setWorkerResultPayloadMib: workerTarget("resultPayloadMib"),
  setWorkerRunMetricsMib: workerTarget("runMetricsMib"),
  setWorkerStagedEvidenceMib: workerTarget("stagedEvidenceMib"),
  setWorkerUnclaimedResultSeconds: workerTarget("unclaimedResultSeconds"),
  setWorkerUnclaimedResults: workerTarget("unclaimedResults"),
  setWorkerUnclaimedResultMib: workerTarget("unclaimedResultMib"),
};

function workerTarget(field: string) {
  return { domain: "openBudget" as const, section: "workerJobs" as const, field };
}

/**
 * Mirrors the native ranges so the mock rejects rather than clamps. The
 * retention bounds come from the Open budget policy's own cross-field
 * invariants: one Parquet subject's fixed 192 MiB retention is a Session's
 * floor, and the fixed 512 MiB attempt high-water mark is its ceiling.
 */
export const SETTING_RANGES = {
  memoryLimitMib: { min: 256, max: null },
  targetPartitions: { min: 0, max: 64 },
  executorThreads: { min: 1, max: 16 },
  batchSize: { min: 512, max: 65536 },
  sessionRetainedMib: { min: 192, max: 512 },
  processRetainedMib: { min: 192, max: 4096 },
  processSessions: { min: 1, max: 64 },
  // The 25 s floor is the admitted range of the persisted settings document;
  // it is kept unchanged so existing documents keep their meaning.
  openDeadlineSeconds: { min: 25, max: 120 },
  // A window under ten rows pages more than it shows, and the ceiling is the
  // one the bounded readers already refuse to exceed for a single request.
  windowRows: { min: 10, max: 500 },
  ...Object.fromEntries(
    WORKER_JOB_SETTINGS_CATALOG.settings.map((setting) => [
      setting.key,
      { min: setting.minimum, max: setting.maximum },
    ]),
  ),
} as const satisfies Record<string, { min: number; max: number | null }>;

function validateMockValue(
  mutation: Exclude<PreferenceMutationRequest, { kind: "resetDomain" | "setPluginDefault" | "setPluginQuerySetting" }>,
  next: ApplicationSettingsView,
): string | null {
  const target = MOCK_MUTATION_TARGETS[mutation.kind];
  const field = target.field;
  // The native rule: null restores the registered default, which must then
  // meet the same cross-field rules as an assigned value.
  const section = next[target.section] as unknown as Record<string, SettingProjection<unknown>>;
  const value: unknown = mutation.value ?? section[field]!.default;
  if (typeof value !== "number") return null;
  if (!Number.isSafeInteger(value)) return "outOfRange:integer";
  const range = Reflect.get(SETTING_RANGES, field) as
    | { min: number; max: number | null }
    | undefined;
  if (!range) return null;
  if (value < range.min) return `outOfRange:${field}`;
  if (range.max !== null && value > range.max) {
    return `outOfRange:${field}`;
  }
  if (
    mutation.kind === "setProcessRetainedMib" &&
    value < next.openBudget.sessionRetainedMib.value
  ) {
    return "incoherent:processRetainedMib";
  }
  if (
    mutation.kind === "setSessionRetainedMib" &&
    value > next.openBudget.processRetainedMib.value
  ) {
    return "incoherent:processRetainedMib";
  }
  const workerJobs = next.workerJobs;
  const nextValue = (fieldName: keyof typeof workerJobs): number | null =>
    field === fieldName
      ? value
      : (workerJobs[fieldName] as SettingProjection<number | null>).value;
  if (
    (field === "queuedJobs" || field === "queuedJobsPerWindow") &&
    (nextValue("queuedJobsPerWindow") ?? 0) > (nextValue("queuedJobs") ?? 0)
  ) {
    return "incoherent:queuedJobsPerWindow";
  }
  if (
    (field === "resultPayloadMib" || field === "unclaimedResultMib") &&
    (nextValue("resultPayloadMib") ?? 0) > (nextValue("unclaimedResultMib") ?? 0)
  ) {
    return "incoherent:unclaimedResultMib";
  }
  if (
    (field === "runMetricsMib" || field === "stagedEvidenceMib") &&
    (nextValue("runMetricsMib") ?? 0) + STAGED_EVIDENCE_HEADROOM_MIB
      > (nextValue("stagedEvidenceMib") ?? 0)
  ) {
    return "incoherent:stagedEvidenceMib";
  }
  return null;
}

function decodePluginId(value: unknown): string {
  if (typeof value !== "string" || !/^[a-z][a-z0-9-]{0,63}$/.test(value)) throw invalidSettings("pluginDefaultInvalid");
  return value;
}

/** A format identity keying a plugin default, as the Host's `valid_format_identifier`. */
function decodeFormatId(value: unknown): string {
  if (typeof value !== "string" || !/^[a-z][A-Za-z0-9]{0,63}$/.test(value)) throw invalidSettings("pluginDefaultInvalid");
  return value;
}
