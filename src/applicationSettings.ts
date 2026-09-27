import { invoke } from "@tauri-apps/api/core";
import {
  listen,
  type EventCallback,
  type EventName,
  type UnlistenFn,
} from "@tauri-apps/api/event";
import { isTauri } from "./api/realm";

export const APPLICATION_SETTINGS_CHANGED_EVENT =
  "prisena://application-settings/changed";

export type AppearanceMode = "system" | "light" | "dark";
export type CodeTheme = "workbench" | "solarized" | "gruvbox" | "github";
export type SettingsDomain =
  | "appearance"
  | "queryEngine"
  | "openBudget"
  | "evidence"
  | "pluginDefaults";

/**
 * When a committed change becomes observable. `immediate` lands in every
 * Window on commit, `nextRun` at the next query Run, `nextOpen` at the next
 * Open Attempt. There is deliberately no restart class.
 */
export type EffectTimingClass =
  | "immediate"
  | "nextOpenOrGenerate"
  | "nextRun"
  | "nextOpen"
  | "nextJob"
  | "nextAdmission"
  | "nextCall";

export type WorkerJobSettingEffect = "nextJob" | "nextAdmission" | "nextCall";
export type WorkerJobSettingKind =
  | "unsignedInteger"
  | "optionalUnsignedInteger";
export type WorkerJobSettingUnit =
  | "count"
  | "mib"
  | "seconds"
  | "rows"
  | "characters";
export type WorkerJobSettingScope =
  | "openJobs"
  | "queryJobs"
  | "generateJobs"
  | "liveReadJobs"
  | "allJobs"
  | "workerAdmission"
  | "controlCalls"
  | "bulkCalls";

export interface WorkerJobSettingDeclaration {
  key: string;
  kind: WorkerJobSettingKind;
  unit: WorkerJobSettingUnit;
  effect: WorkerJobSettingEffect;
  scopes: WorkerJobSettingScope[];
  default: number | null;
  minimum: number;
  maximum: number;
}

export interface WorkerJobSettingConstraint {
  id: string;
  kind: "lessThanOrEqual";
  leftKey: string;
  rightKey: string;
}

export interface WorkerJobSettingsCatalog {
  schemaVersion: "prisena-worker-job-settings-catalog-v1";
  settings: WorkerJobSettingDeclaration[];
  constraints: WorkerJobSettingConstraint[];
}

/** One projected setting: the value in effect, whether stored, and its default. */
export interface SettingProjection<T> {
  value: T;
  modified: boolean;
  default: T;
}

export interface ApplicationSettingsView {
  documentRevision: number;
  pluginDefaults: { parquet: SettingProjection<string> };
  appearance: {
    mode: SettingProjection<AppearanceMode>;
    codeTheme: SettingProjection<CodeTheme>;
  };
  queryEngine: {
    memoryLimitMib: SettingProjection<number | null>;
    diskSpill: SettingProjection<boolean>;
    targetPartitions: SettingProjection<number>;
    batchSize: SettingProjection<number>;
    parquetPushdownFilters: SettingProjection<boolean>;
  };
  openBudget: {
    sessionRetainedMib: SettingProjection<number>;
    processRetainedMib: SettingProjection<number>;
    processSessions: SettingProjection<number>;
    openDeadlineSeconds: SettingProjection<number>;
  };
  evidence: {
    /**
     * How many rows one bounded collection retains and shows before paging.
     *
     * Its own domain rather than a field of Opening & Resources: those are
     * capacity limits whose whole warning is that lowering them can make a
     * source fail to open, and no window length can do that. It is a reading
     * preference with a retention consequence, not a bound on an attempt.
     */
    windowRows: SettingProjection<number>;
  };
  workerJobs: {
    catalog: WorkerJobSettingsCatalog;
    application: {
      catalogState: "verified" | "unresolved";
      policyState: "applied" | "pending" | "unresolved";
      appliedDocumentRevision: number | null;
      constraint:
        | "catalogUnresolved"
        | "workerUnavailable"
        | "acknowledgementPending"
        | "acknowledgementTimedOut"
        | "policyRejected"
        | "workerProtocolFailed"
        | null;
    };
    openConcurrency: SettingProjection<number>;
    queryConcurrency: SettingProjection<number>;
    generateConcurrency: SettingProjection<number>;
    liveReadConcurrency: SettingProjection<number>;
    queuedJobs: SettingProjection<number>;
    queuedJobsPerWindow: SettingProjection<number>;
    queuedParametersMib: SettingProjection<number>;
    controlTimeoutSeconds: SettingProjection<number>;
    transferTimeoutSeconds: SettingProjection<number>;
    credentialWaitSeconds: SettingProjection<number>;
    cancelDrainSeconds: SettingProjection<number>;
    queryExecutionSeconds: SettingProjection<number | null>;
    generateExecutionSeconds: SettingProjection<number | null>;
    resultRows: SettingProjection<number>;
    resultBatchSummaries: SettingProjection<number>;
    resultCellCharacters: SettingProjection<number>;
    resultPayloadMib: SettingProjection<number>;
    unclaimedResultSeconds: SettingProjection<number>;
    unclaimedResults: SettingProjection<number>;
    unclaimedResultMib: SettingProjection<number>;
  };
}

/**
 * Every admitted settings intent. Each exposed setting has its own named
 * variant, so no unvalidated configuration key can reach the native document.
 */
export type SettingsMutation =
  | { kind: "setParquetPlugin"; value: string | null }
  | { kind: "setAppearanceMode"; value: AppearanceMode | null }
  | { kind: "setCodeTheme"; value: CodeTheme | null }
  | { kind: "setMemoryLimitMib"; value: number | null }
  | { kind: "setDiskSpill"; value: boolean | null }
  | { kind: "setTargetPartitions"; value: number | null }
  | { kind: "setBatchSize"; value: number | null }
  | { kind: "setParquetPushdownFilters"; value: boolean | null }
  | { kind: "setSessionRetainedMib"; value: number | null }
  | { kind: "setProcessRetainedMib"; value: number | null }
  | { kind: "setProcessSessions"; value: number | null }
  | { kind: "setOpenDeadlineSeconds"; value: number | null }
  | { kind: "setEvidenceWindowRows"; value: number | null }
  | { kind: "setWorkerOpenConcurrency"; value: number | null }
  | { kind: "setWorkerQueryConcurrency"; value: number | null }
  | { kind: "setWorkerGenerateConcurrency"; value: number | null }
  | { kind: "setWorkerLiveReadConcurrency"; value: number | null }
  | { kind: "setWorkerQueuedJobs"; value: number | null }
  | { kind: "setWorkerQueuedJobsPerWindow"; value: number | null }
  | { kind: "setWorkerQueuedParametersMib"; value: number | null }
  | { kind: "setWorkerControlTimeoutSeconds"; value: number | null }
  | { kind: "setWorkerTransferTimeoutSeconds"; value: number | null }
  | { kind: "setWorkerCredentialWaitSeconds"; value: number | null }
  | { kind: "setWorkerCancelDrainSeconds"; value: number | null }
  | { kind: "setWorkerQueryExecutionSeconds"; value: number | null }
  | { kind: "setWorkerGenerateExecutionSeconds"; value: number | null }
  | { kind: "setWorkerResultRows"; value: number | null }
  | { kind: "setWorkerResultBatchSummaries"; value: number | null }
  | { kind: "setWorkerResultCellCharacters"; value: number | null }
  | { kind: "setWorkerResultPayloadMib"; value: number | null }
  | { kind: "setWorkerUnclaimedResultSeconds"; value: number | null }
  | { kind: "setWorkerUnclaimedResults"; value: number | null }
  | { kind: "setWorkerUnclaimedResultMib"; value: number | null }
  | { kind: "resetDomain"; domain: SettingsDomain };

export const WORKER_JOB_SETTINGS_CATALOG: WorkerJobSettingsCatalog = {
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
    workerSetting("queuedJobs", "unsignedInteger", "count", "nextAdmission", ["workerAdmission"], 64, 1, 1024),
    workerSetting("queuedJobsPerWindow", "unsignedInteger", "count", "nextAdmission", ["workerAdmission"], 32, 1, 1024),
    workerSetting("queuedParametersMib", "unsignedInteger", "mib", "nextAdmission", ["workerAdmission"], 64, 1, 512),
    workerSetting("resultBatchSummaries", "unsignedInteger", "count", "nextJob", ["queryJobs"], 64, 1, 4096),
    workerSetting("resultCellCharacters", "unsignedInteger", "characters", "nextJob", ["queryJobs"], 4096, 64, 65536),
    workerSetting("resultPayloadMib", "unsignedInteger", "mib", "nextJob", ["allJobs"], 8, 1, 64),
    workerSetting("resultRows", "unsignedInteger", "rows", "nextJob", ["queryJobs"], 500, 1, 100000),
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
    },
    {
      id: "result-payload-fits-unclaimed-pool",
      kind: "lessThanOrEqual",
      leftKey: "resultPayloadMib",
      rightKey: "unclaimedResultMib",
    },
  ],
};

function workerSetting(
  key: string,
  kind: WorkerJobSettingKind,
  unit: WorkerJobSettingUnit,
  effect: WorkerJobSettingEffect,
  scopes: WorkerJobSettingScope[],
  defaultValue: number | null,
  minimum: number,
  maximum: number,
): WorkerJobSettingDeclaration {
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
  ) {
    throw invalidSettings("workerJobProjectionIncoherent");
  }
}

export const DEFAULT_SETTINGS_VIEW: ApplicationSettingsView = {
  pluginDefaults: { parquet: { value: "parquet", modified: false, default: "parquet" } },
  documentRevision: 0,
  appearance: {
    mode: { value: "system", modified: false, default: "system" },
    codeTheme: { value: "workbench", modified: false, default: "workbench" },
  },
  queryEngine: {
    memoryLimitMib: { value: null, modified: false, default: null },
    diskSpill: { value: true, modified: false, default: true },
    targetPartitions: { value: 0, modified: false, default: 0 },
    batchSize: { value: 8192, modified: false, default: 8192 },
    parquetPushdownFilters: { value: false, modified: false, default: false },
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
    queryExecutionSeconds: projection(null),
    generateExecutionSeconds: projection(null),
    resultRows: projection(500),
    resultBatchSummaries: projection(64),
    resultCellCharacters: projection(4096),
    resultPayloadMib: projection(8),
    unclaimedResultSeconds: projection(600),
    unclaimedResults: projection(64),
    unclaimedResultMib: projection(64),
  },
};

function projection<T>(value: T): SettingProjection<T> {
  return { value, modified: false, default: value };
}

/** Why an engine option is shown read-only rather than offered for editing. */
export type EngineOptionDisposition =
  | "editable"
  | "unreachableUnderGuard"
  | "notConsulted"
  | "correctnessHazard"
  | "fixedPolicy";

/**
 * One engine option exactly as the pinned engine reports it. The description
 * is DataFusion's own text, so it is evidence rather than Prisena copy and is
 * never translated.
 */
export interface EngineOption {
  key: string;
  value: string | null;
  description: string;
  disposition: EngineOptionDisposition;
}

export async function readEngineOptions(): Promise<EngineOption[]> {
  if (!isTauri()) return BROWSER_MOCK_ENGINE_OPTIONS;
  return invoke<EngineOption[]>("read_engine_options");
}

// A representative slice of the pinned engine's inventory, carrying the same
// shape and the engine's own wording. It is never evidence that the native
// inventory matches.
const BROWSER_MOCK_ENGINE_OPTIONS: EngineOption[] = [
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

export function decodeApplicationSettingsView(value: unknown): ApplicationSettingsView {
  const root = exactRecord(value, [
    "documentRevision",
    "appearance",
    "queryEngine",
    "openBudget",
    "evidence",
    "workerJobs",
    "pluginDefaults",
  ]);
  const documentRevision = nonNegativeInteger(root.documentRevision);
  const pluginDefaults = exactRecord(root.pluginDefaults, ["parquet"]);
  const appearance = exactRecord(root.appearance, ["mode", "codeTheme"]);
  const queryEngine = exactRecord(root.queryEngine, [
    "memoryLimitMib",
    "diskSpill",
    "targetPartitions",
    "batchSize",
    "parquetPushdownFilters",
  ]);
  const openBudget = exactRecord(root.openBudget, [
    "sessionRetainedMib",
    "processRetainedMib",
    "processSessions",
    "openDeadlineSeconds",
  ]);
  const evidence = exactRecord(root.evidence, ["windowRows"]);
  const workerJobs = exactRecord(root.workerJobs, [
    "catalog",
    "application",
    "openConcurrency",
    "queryConcurrency",
    "generateConcurrency",
    "liveReadConcurrency",
    "queuedJobs",
    "queuedJobsPerWindow",
    "queuedParametersMib",
    "controlTimeoutSeconds",
    "transferTimeoutSeconds",
    "credentialWaitSeconds",
    "cancelDrainSeconds",
    "queryExecutionSeconds",
    "generateExecutionSeconds",
    "resultRows",
    "resultBatchSummaries",
    "resultCellCharacters",
    "resultPayloadMib",
    "unclaimedResultSeconds",
    "unclaimedResults",
    "unclaimedResultMib",
  ]);
  const application = decodeWorkerJobApplication(
    workerJobs.application,
    documentRevision,
  );
  if (!sameJsonValue(workerJobs.catalog, WORKER_JOB_SETTINGS_CATALOG)) {
    throw invalidSettings("workerJobCatalogMismatch");
  }

  const decoded: ApplicationSettingsView = {
    documentRevision,
    pluginDefaults: { parquet: decodeProjection(pluginDefaults.parquet, decodePluginId) },
    appearance: {
      mode: decodeProjection(appearance.mode, (candidate) =>
        oneOf(candidate, ["system", "light", "dark"] as const)),
      codeTheme: decodeProjection(appearance.codeTheme, (candidate) =>
        oneOf(candidate, ["workbench", "solarized", "gruvbox", "github"] as const)),
    },
    queryEngine: {
      memoryLimitMib: decodeProjection(queryEngine.memoryLimitMib, nullableInteger),
      diskSpill: decodeProjection(queryEngine.diskSpill, booleanValue),
      targetPartitions: decodeProjection(queryEngine.targetPartitions, nonNegativeInteger),
      batchSize: decodeProjection(queryEngine.batchSize, nonNegativeInteger),
      parquetPushdownFilters: decodeProjection(
        queryEngine.parquetPushdownFilters,
        booleanValue,
      ),
    },
    openBudget: {
      sessionRetainedMib: decodeProjection(
        openBudget.sessionRetainedMib,
        nonNegativeInteger,
      ),
      processRetainedMib: decodeProjection(
        openBudget.processRetainedMib,
        nonNegativeInteger,
      ),
      processSessions: decodeProjection(openBudget.processSessions, nonNegativeInteger),
      openDeadlineSeconds: decodeProjection(
        openBudget.openDeadlineSeconds,
        nonNegativeInteger,
      ),
    },
    evidence: {
      windowRows: decodeProjection(evidence.windowRows, nonNegativeInteger),
    },
    workerJobs: {
      catalog: structuredClone(WORKER_JOB_SETTINGS_CATALOG),
      application,
      openConcurrency: decodeProjection(workerJobs.openConcurrency, nonNegativeInteger),
      queryConcurrency: decodeProjection(workerJobs.queryConcurrency, nonNegativeInteger),
      generateConcurrency: decodeProjection(
        workerJobs.generateConcurrency,
        nonNegativeInteger,
      ),
      liveReadConcurrency: decodeProjection(
        workerJobs.liveReadConcurrency,
        nonNegativeInteger,
      ),
      queuedJobs: decodeProjection(workerJobs.queuedJobs, nonNegativeInteger),
      queuedJobsPerWindow: decodeProjection(
        workerJobs.queuedJobsPerWindow,
        nonNegativeInteger,
      ),
      queuedParametersMib: decodeProjection(
        workerJobs.queuedParametersMib,
        nonNegativeInteger,
      ),
      controlTimeoutSeconds: decodeProjection(
        workerJobs.controlTimeoutSeconds,
        nonNegativeInteger,
      ),
      transferTimeoutSeconds: decodeProjection(
        workerJobs.transferTimeoutSeconds,
        nonNegativeInteger,
      ),
      credentialWaitSeconds: decodeProjection(
        workerJobs.credentialWaitSeconds,
        nonNegativeInteger,
      ),
      cancelDrainSeconds: decodeProjection(
        workerJobs.cancelDrainSeconds,
        nonNegativeInteger,
      ),
      queryExecutionSeconds: decodeProjection(
        workerJobs.queryExecutionSeconds,
        nullableInteger,
      ),
      generateExecutionSeconds: decodeProjection(
        workerJobs.generateExecutionSeconds,
        nullableInteger,
      ),
      resultRows: decodeProjection(workerJobs.resultRows, nonNegativeInteger),
      resultBatchSummaries: decodeProjection(
        workerJobs.resultBatchSummaries,
        nonNegativeInteger,
      ),
      resultCellCharacters: decodeProjection(
        workerJobs.resultCellCharacters,
        nonNegativeInteger,
      ),
      resultPayloadMib: decodeProjection(
        workerJobs.resultPayloadMib,
        nonNegativeInteger,
      ),
      unclaimedResultSeconds: decodeProjection(
        workerJobs.unclaimedResultSeconds,
        nonNegativeInteger,
      ),
      unclaimedResults: decodeProjection(
        workerJobs.unclaimedResults,
        nonNegativeInteger,
      ),
      unclaimedResultMib: decodeProjection(
        workerJobs.unclaimedResultMib,
        nonNegativeInteger,
      ),
    },
  };
  validateDecodedWorkerJobs(decoded.workerJobs);
  return decoded;
}

function decodeWorkerJobApplication(
  value: unknown,
  documentRevision: number,
): ApplicationSettingsView["workerJobs"]["application"] {
  const record = exactRecord(value, [
    "catalogState",
    "policyState",
    "appliedDocumentRevision",
    "constraint",
  ]);
  const catalogState = oneOf(record.catalogState, ["verified", "unresolved"] as const);
  const policyState = oneOf(record.policyState, ["applied", "pending", "unresolved"] as const);
  const appliedDocumentRevision = nullableInteger(record.appliedDocumentRevision);
  const constraint = record.constraint === null
    ? null
    : oneOf(record.constraint, [
      "catalogUnresolved",
      "workerUnavailable",
      "acknowledgementPending",
      "acknowledgementTimedOut",
      "policyRejected",
      "workerProtocolFailed",
    ] as const);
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
  return { catalogState, policyState, appliedDocumentRevision, constraint };
}

function decodeProjection<T>(
  value: unknown,
  decode: (candidate: unknown) => T,
): SettingProjection<T> {
  const record = exactRecord(value, ["value", "modified", "default"]);
  return {
    value: decode(record.value),
    modified: booleanValue(record.modified),
    default: decode(record.default),
  };
}

function exactRecord(value: unknown, keys: readonly string[]): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw invalidSettings("applicationSettingsInvalid");
  }
  const actual = Object.keys(value).sort();
  const expected = [...keys].sort();
  if (actual.length !== expected.length || actual.some((key, index) => key !== expected[index])) {
    throw invalidSettings("applicationSettingsInvalid");
  }
  return value as Record<string, unknown>;
}

function nonNegativeInteger(value: unknown): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    throw invalidSettings("applicationSettingsInvalid");
  }
  return value as number;
}

function nullableInteger(value: unknown): number | null {
  return value === null ? null : nonNegativeInteger(value);
}

function booleanValue(value: unknown): boolean {
  if (typeof value !== "boolean") throw invalidSettings("applicationSettingsInvalid");
  return value;
}

function oneOf<const T extends readonly string[]>(value: unknown, options: T): T[number] {
  if (typeof value !== "string" || !options.includes(value)) {
    throw invalidSettings("applicationSettingsInvalid");
  }
  return value as T[number];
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
}

export async function readApplicationSettings(): Promise<ApplicationSettingsView> {
  if (!isTauri()) return cloneView(mockView);
  return decodeApplicationSettingsView(await invoke<unknown>("read_application_settings"));
}

/**
 * Narrow read-only fallback for local work in a second application process,
 * keyed like the full view's `pluginDefaults`.
 */
export interface LocalPluginDefaultView {
  documentRevision: number;
  pluginDefaults: Readonly<Record<keyof ApplicationSettingsView["pluginDefaults"], string>>;
}

export async function readLocalPluginDefault(): Promise<LocalPluginDefaultView> {
  if (!isTauri()) return {
    documentRevision: mockView.documentRevision,
    pluginDefaults: { parquet: mockView.pluginDefaults.parquet.value },
  };
  // The native fallback answers the one persisted schema-V5 default.
  const view = exactRecord(await invoke<unknown>("read_local_plugin_default"),
    ["documentRevision", "pluginId"]);
  return {
    documentRevision: nonNegativeInteger(view.documentRevision),
    pluginDefaults: { parquet: decodePluginId(view.pluginId) },
  };
}

export async function applyApplicationSettingsMutation(
  expectedDocumentRevision: number,
  mutation: SettingsMutation,
): Promise<ApplicationSettingsView> {
  if (!isTauri()) {
    return applyMockMutation(expectedDocumentRevision, mutation);
  }
  try {
    const view = await invoke<unknown>(
      "apply_application_settings_mutation",
      { expectedDocumentRevision, mutation },
    );
    return decodeApplicationSettingsView(view);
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
  listenForEvent: ApplicationSettingsListen = listen,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    mockSubscribers.add(onChanged);
    return () => {
      mockSubscribers.delete(onChanged);
    };
  }
  return listenForEvent(APPLICATION_SETTINGS_CHANGED_EVENT, (event) => {
    const payload = event.payload;
    if (!payload || typeof payload !== "object") return;
    const documentRevision = Reflect.get(payload, "documentRevision");
    if (!Number.isSafeInteger(documentRevision) || documentRevision < 0) return;
    try {
      onChanged(decodeApplicationSettingsView(payload));
    } catch {
      return;
    }
  });
}

function cloneView(view: ApplicationSettingsView): ApplicationSettingsView {
  return structuredClone(view);
}

function applyMockMutation(
  expectedDocumentRevision: number,
  mutation: SettingsMutation,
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
  } else {
    const target = MOCK_MUTATION_TARGETS[mutation.kind];
    const domain = next[target.section] as unknown as Record<
      string,
      SettingProjection<unknown>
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
  const published = cloneView(next);
  for (const subscriber of mockSubscribers) subscriber(cloneView(next));
  return Promise.resolve(published);
}

function isSettingProjection(value: unknown): value is SettingProjection<unknown> {
  return Boolean(value && typeof value === "object" && "modified" in value && "default" in value);
}

const MOCK_MUTATION_TARGETS: Record<
  Exclude<SettingsMutation["kind"], "resetDomain">,
  {
    domain: SettingsDomain;
    section: "appearance" | "queryEngine" | "openBudget" | "evidence" | "workerJobs" | "pluginDefaults";
    field: string;
  }
> = {
  setParquetPlugin: { domain: "pluginDefaults", section: "pluginDefaults", field: "parquet" },
  setAppearanceMode: { domain: "appearance", section: "appearance", field: "mode" },
  setCodeTheme: { domain: "appearance", section: "appearance", field: "codeTheme" },
  setMemoryLimitMib: { domain: "queryEngine", section: "queryEngine", field: "memoryLimitMib" },
  setDiskSpill: { domain: "queryEngine", section: "queryEngine", field: "diskSpill" },
  setTargetPartitions: { domain: "queryEngine", section: "queryEngine", field: "targetPartitions" },
  setBatchSize: { domain: "queryEngine", section: "queryEngine", field: "batchSize" },
  setParquetPushdownFilters: {
    domain: "queryEngine",
    section: "queryEngine",
    field: "parquetPushdownFilters",
  },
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
  setWorkerQueryExecutionSeconds: workerTarget("queryExecutionSeconds"),
  setWorkerGenerateExecutionSeconds: workerTarget("generateExecutionSeconds"),
  setWorkerResultRows: workerTarget("resultRows"),
  setWorkerResultBatchSummaries: workerTarget("resultBatchSummaries"),
  setWorkerResultCellCharacters: workerTarget("resultCellCharacters"),
  setWorkerResultPayloadMib: workerTarget("resultPayloadMib"),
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
  mutation: Exclude<SettingsMutation, { kind: "resetDomain" }>,
  next: ApplicationSettingsView,
): string | null {
  if (mutation.kind === "setParquetPlugin" && mutation.value !== null) {
    try { decodePluginId(mutation.value); } catch { return "outOfRange:pluginDefaults.parquet"; }
  }
  if (typeof mutation.value !== "number") return null;
  const field = MOCK_MUTATION_TARGETS[mutation.kind].field;
  const range = Reflect.get(SETTING_RANGES, field) as
    | { min: number; max: number | null }
    | undefined;
  if (!range) return null;
  if (mutation.value < range.min) return `outOfRange:${field}`;
  if (range.max !== null && mutation.value > range.max) {
    return `outOfRange:${field}`;
  }
  if (
    mutation.kind === "setProcessRetainedMib" &&
    mutation.value < next.openBudget.sessionRetainedMib.value
  ) {
    return "incoherent:processRetainedMib";
  }
  if (
    mutation.kind === "setSessionRetainedMib" &&
    mutation.value > next.openBudget.processRetainedMib.value
  ) {
    return "incoherent:processRetainedMib";
  }
  const workerJobs = next.workerJobs;
  const nextValue = (fieldName: keyof typeof workerJobs): number | null =>
    field === fieldName
      ? mutation.value as number | null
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
  return null;
}

function decodePluginId(value: unknown): string {
  if (typeof value !== "string" || !/^[a-z][a-z0-9-]{0,63}$/.test(value)) throw invalidSettings("pluginDefaultInvalid");
  return value;
}
