import { invoke } from "@tauri-apps/api/core";
import {
  listen,
  type EventCallback,
  type EventName,
  type UnlistenFn,
} from "@tauri-apps/api/event";
import { isTauri } from "./api";

export const APPLICATION_SETTINGS_CHANGED_EVENT =
  "prisena://application-settings/changed";

export type AppearanceMode = "system" | "light" | "dark";
export type CodeTheme = "workbench" | "solarized" | "gruvbox" | "github";
export type SettingsDomain =
  | "appearance"
  | "queryEngine"
  | "openBudget"
  | "evidence";

/**
 * When a committed change becomes observable. `immediate` lands in every
 * Window on commit, `nextRun` at the next query Run, `nextOpen` at the next
 * Open Attempt. There is deliberately no restart class.
 */
export type EffectTimingClass = "immediate" | "nextRun" | "nextOpen";

/** One projected setting: the value in effect, whether stored, and its default. */
export interface SettingProjection<T> {
  value: T;
  modified: boolean;
  default: T;
}

export interface ApplicationSettingsView {
  documentRevision: number;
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
}

/**
 * Every admitted settings intent. Each exposed setting has its own named
 * variant, so no unvalidated configuration key can reach the native document.
 */
export type SettingsMutation =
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
  | { kind: "resetDomain"; domain: SettingsDomain };

export const DEFAULT_SETTINGS_VIEW: ApplicationSettingsView = {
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
};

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
  return invoke<ApplicationSettingsView>("read_application_settings");
}

export async function applyApplicationSettingsMutation(
  expectedDocumentRevision: number,
  mutation: SettingsMutation,
): Promise<ApplicationSettingsView> {
  if (!isTauri()) {
    return applyMockMutation(expectedDocumentRevision, mutation);
  }
  try {
    return await invoke<ApplicationSettingsView>(
      "apply_application_settings_mutation",
      { expectedDocumentRevision, mutation },
    );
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
    onChanged(payload as ApplicationSettingsView);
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
    const domain = next[mutation.domain] as Record<
      string,
      SettingProjection<unknown>
    >;
    for (const projection of Object.values(domain)) {
      if (!projection.modified) continue;
      projection.value = projection.default;
      projection.modified = false;
      changed = true;
    }
  } else {
    const target = MOCK_MUTATION_TARGETS[mutation.kind];
    const domain = next[target.domain] as Record<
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

  if (changed) next.documentRevision += 1;
  mockView = next;
  const published = cloneView(next);
  for (const subscriber of mockSubscribers) subscriber(cloneView(next));
  return Promise.resolve(published);
}

const MOCK_MUTATION_TARGETS: Record<
  Exclude<SettingsMutation["kind"], "resetDomain">,
  { domain: SettingsDomain; field: string }
> = {
  setAppearanceMode: { domain: "appearance", field: "mode" },
  setCodeTheme: { domain: "appearance", field: "codeTheme" },
  setMemoryLimitMib: { domain: "queryEngine", field: "memoryLimitMib" },
  setDiskSpill: { domain: "queryEngine", field: "diskSpill" },
  setTargetPartitions: { domain: "queryEngine", field: "targetPartitions" },
  setBatchSize: { domain: "queryEngine", field: "batchSize" },
  setParquetPushdownFilters: {
    domain: "queryEngine",
    field: "parquetPushdownFilters",
  },
  setSessionRetainedMib: { domain: "openBudget", field: "sessionRetainedMib" },
  setProcessRetainedMib: { domain: "openBudget", field: "processRetainedMib" },
  setProcessSessions: { domain: "openBudget", field: "processSessions" },
  setOpenDeadlineSeconds: { domain: "openBudget", field: "openDeadlineSeconds" },
  setEvidenceWindowRows: { domain: "evidence", field: "windowRows" },
};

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
  // The Paimon history capture deadline and its final-validation reserve must
  // both fit inside the Open deadline, which puts the floor at 25s.
  openDeadlineSeconds: { min: 25, max: 120 },
  // A window under ten rows pages more than it shows, and the ceiling is the
  // one the bounded readers already refuse to exceed for a single request.
  windowRows: { min: 10, max: 500 },
} as const satisfies Record<string, { min: number; max: number | null }>;

function validateMockValue(
  mutation: Exclude<SettingsMutation, { kind: "resetDomain" }>,
  next: ApplicationSettingsView,
): string | null {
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
  return null;
}
