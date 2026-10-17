import type { MessageKey } from "../../i18n";
import { BUILD_GENERATOR, BUILD_QUERY, SELECTED_PLUGIN_MANIFESTS } from "../../buildSelection";
import {
  SETTING_RANGES,
  WORKER_JOB_SETTINGS_CATALOG,
  declaredQuerySettings,
  pluginQuerySettingProjection,
  type ApplicationSettingsView,
  type DeclaredQuerySetting,
  type EffectTimingClass,
  type SettingProjection,
  type SettingsDomain,
  type SettingsMutation,
  type WorkerJobSettingDeclaration,
} from "../../applicationSettings";

/**
 * The registered settings contract, adapted from the Code-OSS configuration
 * registry grammar: one declarative descriptor per admitted setting drives the
 * surface, so the GUI cannot drift from what the document accepts. Adding a
 * setting here does not widen the native command surface — every descriptor
 * maps to one already-admitted typed mutation.
 */

export type EnumOption<T extends string> = { value: T } & (
  { label: MessageKey } | { literalLabel: string }
);

export type ControlSpec =
  | { kind: "enum"; options: ReadonlyArray<EnumOption<string>> }
  | { kind: "boolean" }
  | {
    kind: "number";
    min: number;
    max: number | null;
    unit?: MessageKey;
    /** Rendered when the field is empty; only nullable numbers accept empty. */
    emptyLabel?: MessageKey;
    /** Label shown for a value the engine treats as "choose for me". */
    automaticAt?: number;
  };

export interface SettingDescriptor {
  /** The stable setting identifier, also shown by Copy ID. */
  id: string;
  /**
   * The pinned engine's own configuration key, shown so a value here can be
   * matched against DataFusion's documentation and against
   * `information_schema.df_settings`. Absent where a setting selects engine
   * machinery that has no configuration key of its own.
   */
  engineKey?: string;
  domain: SettingsDomain;
  label: MessageKey;
  /**
   * Messages the label names, each translated into its placeholder, such as
   * the format a whole-plugin default applies to (`settingLabel`).
   */
  labelParams?: Readonly<Record<string, MessageKey>>;
  description: MessageKey;
  /** Absent for `immediate`, which needs no badge. */
  timing: EffectTimingClass;
  /** A mandatory disclosure the catalog requires next to the control. */
  scopeNote?: MessageKey;
  control: ControlSpec;
  /**
   * Whether the view presents this setting; absent means always. A plugin
   * default exists only for a format the Host's Worker described.
   */
  present?(view: ApplicationSettingsView): boolean;
  read(view: ApplicationSettingsView): SettingProjection<never>;
  /** `null` restores the registered default. */
  mutate(value: string | number | boolean | null): SettingsMutation;
}

/** A setting's label, its message parameters translated first. */
export function settingLabel(
  descriptor: Pick<SettingDescriptor, "label" | "labelParams">,
  t: (key: MessageKey, values?: Record<string, string | number>) => string,
): string {
  const params = descriptor.labelParams === undefined
    ? undefined
    : Object.fromEntries(Object.entries(descriptor.labelParams).map(([name, key]) => [name, t(key)]));
  return t(descriptor.label, params);
}

export interface DomainDescriptor {
  id: SettingsDomain;
  label: MessageKey;
  /** A guarded domain hides behind an explicit reveal. */
  guarded: boolean;
}

const ALL_SETTINGS_DOMAINS: ReadonlyArray<DomainDescriptor> = [
  { id: "appearance", label: "settings.domain.appearance", guarded: false },
  { id: "queryEngine", label: "settings.domain.queryEngine", guarded: false },
  { id: "openBudget", label: "settings.domain.openBudget", guarded: true },
  { id: "evidence", label: "settings.domain.evidence", guarded: false },
  { id: "pluginDefaults", label: "settings.domain.pluginDefaults", guarded: false },
];

export function settingsDomainsForBuild(querySelected: boolean): ReadonlyArray<DomainDescriptor> {
  return ALL_SETTINGS_DOMAINS.filter((domain) => querySelected || domain.id !== "queryEngine");
}

export const SETTINGS_DOMAINS = settingsDomainsForBuild(BUILD_QUERY);

// `read` is projected through a permissive cast because each descriptor reads a
// differently-typed projection out of one view; the control spec is what keeps
// rendering honest.
type AnyProjection = SettingProjection<never>;
const project = (value: unknown): AnyProjection => value as AnyProjection;


const BASE_SETTINGS_CATALOG: ReadonlyArray<SettingDescriptor> = [
  {
    id: "appearance.mode",
    domain: "appearance",
    label: "settings.appearance.mode",
    description: "settings.appearance.modeDescription",
    timing: "immediate",
    control: {
      kind: "enum",
      options: [
        { value: "system", label: "appearance.system" },
        { value: "light", label: "appearance.light" },
        { value: "dark", label: "appearance.dark" },
      ],
    },
    read: (view) => project(view.appearance.mode),
    mutate: (value) => ({
      kind: "setAppearanceMode",
      value: value === null || value === "system" ? null : (value as "light" | "dark"),
    }),
  },
  {
    id: "appearance.codeTheme",
    domain: "appearance",
    label: "settings.appearance.codeTheme",
    description: "settings.appearance.codeThemeDescription",
    timing: "immediate",
    control: {
      kind: "enum",
      options: [
        { value: "workbench", label: "settings.codeTheme.workbench" },
        { value: "github", label: "settings.codeTheme.github" },
        { value: "gruvbox", label: "settings.codeTheme.gruvbox" },
        { value: "solarized", label: "settings.codeTheme.solarized" },
      ],
    },
    read: (view) => project(view.appearance.codeTheme),
    mutate: (value) => ({
      kind: "setCodeTheme",
      value: value === null || value === "workbench"
        ? null
        : (value as "solarized" | "gruvbox" | "github"),
    }),
  },
  {
    id: "appearance.highRefreshRate",
    domain: "appearance",
    label: "settings.appearance.highRefreshRate",
    description: "settings.appearance.highRefreshRateDescription",
    scopeNote: "settings.appearance.highRefreshRateScope",
    timing: "nextLaunch",
    control: { kind: "boolean" },
    read: (view) => project(view.appearance.highRefreshRate),
    mutate: (value) => ({ kind: "setHighRefreshRate", value: value as boolean | null }),
  },
  {
    id: "queryEngine.memoryLimitMib",
    engineKey: "datafusion.runtime.memory_limit",
    domain: "queryEngine",
    label: "settings.queryEngine.memoryLimit",
    description: "settings.queryEngine.memoryLimitDescription",
    timing: "nextRun",
    control: {
      kind: "number",
      min: SETTING_RANGES.memoryLimitMib.min,
      max: SETTING_RANGES.memoryLimitMib.max,
      unit: "settings.unit.mib",
      emptyLabel: "settings.queryEngine.memoryLimitEmpty",
    },
    read: (view) => project(view.queryEngine.memoryLimitMib),
    mutate: (value) => ({
      kind: "setMemoryLimitMib",
      value: value === null ? null : Number(value),
    }),
  },
  {
    id: "queryEngine.diskSpill",
    domain: "queryEngine",
    label: "settings.queryEngine.diskSpill",
    description: "settings.queryEngine.diskSpillDescription",
    timing: "nextRun",
    scopeNote: "settings.queryEngine.diskSpillNote",
    control: { kind: "boolean" },
    read: (view) => project(view.queryEngine.diskSpill),
    mutate: (value) => ({ kind: "setDiskSpill", value: value as boolean | null }),
  },
  {
    id: "queryEngine.executorThreads",
    domain: "queryEngine",
    label: "settings.queryEngine.executorThreads",
    description: "settings.queryEngine.executorThreadsDescription",
    timing: "nextRun",
    control: { kind: "number", min: SETTING_RANGES.executorThreads.min, max: SETTING_RANGES.executorThreads.max },
    read: (view) => project(view.queryEngine.executorThreads),
    mutate: (value) => ({ kind: "setExecutorThreads", value: value as number | null }),
  },
  {
    id: "queryEngine.targetPartitions",
    engineKey: "datafusion.execution.target_partitions",
    domain: "queryEngine",
    label: "settings.queryEngine.targetPartitions",
    description: "settings.queryEngine.targetPartitionsDescription",
    timing: "nextRun",
    control: {
      kind: "number",
      min: SETTING_RANGES.targetPartitions.min,
      max: SETTING_RANGES.targetPartitions.max,
      automaticAt: 0,
    },
    read: (view) => project(view.queryEngine.targetPartitions),
    mutate: (value) => ({
      kind: "setTargetPartitions",
      value: value === null ? null : Number(value),
    }),
  },
  {
    id: "queryEngine.batchSize",
    engineKey: "datafusion.execution.batch_size",
    domain: "queryEngine",
    label: "settings.queryEngine.batchSize",
    description: "settings.queryEngine.batchSizeDescription",
    timing: "nextRun",
    control: {
      kind: "number",
      min: SETTING_RANGES.batchSize.min,
      max: SETTING_RANGES.batchSize.max,
      unit: "settings.unit.rows",
    },
    read: (view) => project(view.queryEngine.batchSize),
    mutate: (value) => ({
      kind: "setBatchSize",
      value: value === null ? null : Number(value),
    }),
  },
  {
    id: "openBudget.sessionRetainedMib",
    domain: "openBudget",
    label: "settings.openBudget.sessionRetained",
    description: "settings.openBudget.sessionRetainedDescription",
    timing: "nextOpen",
    control: {
      kind: "number",
      min: SETTING_RANGES.sessionRetainedMib.min,
      max: SETTING_RANGES.sessionRetainedMib.max,
      unit: "settings.unit.mib",
    },
    read: (view) => project(view.openBudget.sessionRetainedMib),
    mutate: (value) => ({
      kind: "setSessionRetainedMib",
      value: value === null ? null : Number(value),
    }),
  },
  {
    id: "openBudget.processRetainedMib",
    domain: "openBudget",
    label: "settings.openBudget.processRetained",
    description: "settings.openBudget.processRetainedDescription",
    timing: "nextOpen",
    control: {
      kind: "number",
      min: SETTING_RANGES.processRetainedMib.min,
      max: SETTING_RANGES.processRetainedMib.max,
      unit: "settings.unit.mib",
    },
    read: (view) => project(view.openBudget.processRetainedMib),
    mutate: (value) => ({
      kind: "setProcessRetainedMib",
      value: value === null ? null : Number(value),
    }),
  },
  {
    id: "openBudget.processSessions",
    domain: "openBudget",
    label: "settings.openBudget.processSessions",
    description: "settings.openBudget.processSessionsDescription",
    timing: "nextOpen",
    control: {
      kind: "number",
      min: SETTING_RANGES.processSessions.min,
      max: SETTING_RANGES.processSessions.max,
    },
    read: (view) => project(view.openBudget.processSessions),
    mutate: (value) => ({
      kind: "setProcessSessions",
      value: value === null ? null : Number(value),
    }),
  },
  {
    id: "openBudget.openDeadlineSeconds",
    domain: "openBudget",
    label: "settings.openBudget.openDeadline",
    description: "settings.openBudget.openDeadlineDescription",
    timing: "nextOpen",
    control: {
      kind: "number",
      min: SETTING_RANGES.openDeadlineSeconds.min,
      max: SETTING_RANGES.openDeadlineSeconds.max,
      unit: "settings.unit.seconds",
    },
    read: (view) => project(view.openBudget.openDeadlineSeconds),
    mutate: (value) => ({
      kind: "setOpenDeadlineSeconds",
      value: value === null ? null : Number(value),
    }),
  },
  {
    id: "evidence.windowRows",
    domain: "evidence",
    label: "settings.evidence.windowRows",
    description: "settings.evidence.windowRowsDescription",
    // A window length is read when the next window is requested, not applied to
    // the windows a Session already retains.
    timing: "nextOpen",
    control: {
      kind: "number",
      min: SETTING_RANGES.windowRows.min,
      max: SETTING_RANGES.windowRows.max,
      unit: "settings.unit.rows",
    },
    read: (view) => project(view.evidence.windowRows),
    mutate: (value) => ({
      kind: "setEvidenceWindowRows",
      value: value === null ? null : Number(value),
    }),
  },
];

/**
 * One Query Engine switch per key the selected plugins declare
 * (`querySettings` in their `plugin.json`), after the engine's own settings.
 * Its words are the plugin's own messages, its default its declaration's,
 * and the first DataFusion key it assigns is the one shown beside it.
 */
export function pluginQuerySettingDescriptors(
  settings: ReadonlyArray<DeclaredQuerySetting> = declaredQuerySettings(),
): ReadonlyArray<SettingDescriptor> {
  return settings.map((setting): SettingDescriptor => ({
    id: `queryEngine.${setting.key}`,
    engineKey: setting.engineKeys[0],
    domain: "queryEngine",
    label: setting.label as MessageKey,
    description: setting.description as MessageKey,
    timing: "nextRun",
    ...(setting.note === null ? {} : { scopeNote: setting.note as MessageKey }),
    control: { kind: "boolean" },
    read: (view) => project(pluginQuerySettingProjection(view, setting)),
    mutate: (value) => ({ kind: "setPluginQuerySetting", key: setting.key, value: value as boolean | null }),
  }));
}

/**
 * One whole-plugin default per built format, in `open.order`: the Settings
 * document keys each by its format, and its choices are that format's
 * selected plugins, read from their manifests. A format the Host describes no
 * plugin of has no projection, so its row is not presented.
 */
export function pluginDefaultDescriptors(
  manifests: typeof SELECTED_PLUGIN_MANIFESTS = SELECTED_PLUGIN_MANIFESTS,
): ReadonlyArray<SettingDescriptor> {
  const formats = new Map<string, (typeof manifests)[number][]>();
  for (const manifest of manifests) {
    formats.set(manifest.formatId, [...(formats.get(manifest.formatId) ?? []), manifest]);
  }
  return [...formats].map(([formatId, plugins]): SettingDescriptor => {
    return {
      id: `pluginDefaults.${formatId}`,
      domain: "pluginDefaults",
      // The format's name is its first plugin's Open label, e.g. "Parquet file".
      label: "settings.plugins.default",
      labelParams: { format: plugins[0]!.open.label },
      description: "settings.plugins.description",
      timing: "nextOpenOrGenerate",
      control: { kind: "enum", options: plugins.map((plugin) => ({ value: plugin.id, literalLabel: plugin.id })) },
      present: (view) => Object.hasOwn(view.pluginDefaults, formatId),
      read: (view) => project(view.pluginDefaults[formatId]),
      mutate: (value) => ({ kind: "setPluginDefault", formatId, value: value === null ? null : String(value) }),
    };
  });
}

const WORKER_MUTATIONS = {
  openConcurrency: "setWorkerOpenConcurrency",
  queryConcurrency: "setWorkerQueryConcurrency",
  queryMemoryMib: "setWorkerQueryMemoryMib",
  queryExecutionUnits: "setWorkerQueryExecutionUnits",
  generateConcurrency: "setWorkerGenerateConcurrency",
  liveReadConcurrency: "setWorkerLiveReadConcurrency",
  queuedJobs: "setWorkerQueuedJobs",
  queuedJobsPerWindow: "setWorkerQueuedJobsPerWindow",
  queuedParametersMib: "setWorkerQueuedParametersMib",
  controlTimeoutSeconds: "setWorkerControlTimeoutSeconds",
  transferTimeoutSeconds: "setWorkerTransferTimeoutSeconds",
  credentialWaitSeconds: "setWorkerCredentialWaitSeconds",
  cancelDrainSeconds: "setWorkerCancelDrainSeconds",
  queryExecutionSeconds: "setWorkerQueryExecutionSeconds",
  generateExecutionSeconds: "setWorkerGenerateExecutionSeconds",
  resultRows: "setWorkerResultRows",
  resultBatchSummaries: "setWorkerResultBatchSummaries",
  resultCellCharacters: "setWorkerResultCellCharacters",
  resultPayloadMib: "setWorkerResultPayloadMib",
  runMetricsMib: "setWorkerRunMetricsMib",
  stagedEvidenceMib: "setWorkerStagedEvidenceMib",
  unclaimedResultSeconds: "setWorkerUnclaimedResultSeconds",
  unclaimedResults: "setWorkerUnclaimedResults",
  unclaimedResultMib: "setWorkerUnclaimedResultMib",
} as const;

type WorkerSettingKey = keyof typeof WORKER_MUTATIONS;

function workerSettingDescriptor(
  declaration: WorkerJobSettingDeclaration,
): SettingDescriptor {
  const key = declaration.key as WorkerSettingKey;
  const unit = declaration.unit === "mib"
    ? "settings.unit.mib"
    : declaration.unit === "seconds"
      ? "settings.unit.seconds"
      : declaration.unit === "rows"
        ? "settings.unit.rows"
        : declaration.unit === "characters"
          ? "settings.unit.characters"
        : undefined;
  return {
    id: `workerJobs.${key}`,
    domain: "openBudget",
    label: `settings.workerJobs.${key}` as MessageKey,
    description: `settings.workerJobs.${key}Description` as MessageKey,
    timing: declaration.effect,
    control: {
      kind: "number",
      min: declaration.minimum,
      max: declaration.maximum,
      unit,
      emptyLabel: declaration.kind === "optionalUnsignedInteger"
        ? key === "queryMemoryMib" || key === "queryExecutionUnits" ? "settings.queryEngine.memoryLimitEmpty" : "settings.workerJobs.noTimeout"
        : undefined,
    },
    read: (view) => project(view.workerJobs[key]),
    mutate: (value) => ({
      kind: WORKER_MUTATIONS[key],
      value: value === null ? null : Number(value),
    } as SettingsMutation),
  };
}

export function settingsCatalogForBuild(
  querySelected: boolean,
  generatorSelected: boolean,
): ReadonlyArray<SettingDescriptor> {
  const base = BASE_SETTINGS_CATALOG.filter((descriptor) => querySelected || descriptor.domain !== "queryEngine");
  // The plugins' switches follow the engine's own Query Engine settings.
  const engineEnd = base.map((descriptor) => descriptor.domain).lastIndexOf("queryEngine") + 1;
  return [
    ...base.slice(0, engineEnd),
    ...(querySelected ? pluginQuerySettingDescriptors() : []),
    ...base.slice(engineEnd),
    ...pluginDefaultDescriptors(),
    ...WORKER_JOB_SETTINGS_CATALOG.settings
      // Scope comes from the shared native catalog. Retain settings that govern
      // any selected Job class, all Jobs, admissions, or control/bulk calls.
      .filter((declaration) => declaration.scopes.some((scope) =>
        (scope !== "queryJobs" || querySelected)
        && (scope !== "generateJobs" || generatorSelected)))
      .map(workerSettingDescriptor),
  ];
}

export const SETTINGS_CATALOG = settingsCatalogForBuild(BUILD_QUERY, BUILD_GENERATOR);

/**
 * Renders one setting value the way its control presents it, so a stated
 * default reads as the same thing the user would pick — "Unlimited" rather
 * than an empty string, "Automatic" rather than a bare 0.
 */
export function formatSettingValue(
  descriptor: SettingDescriptor,
  value: unknown,
  t: (key: MessageKey, values?: Record<string, string | number>) => string,
): string {
  const control = descriptor.control;
  if (control.kind === "boolean") {
    return t(value === true ? "settings.value.on" : "settings.value.off");
  }
  if (control.kind === "enum") {
    const option = control.options.find((entry) => entry.value === value);
    return option ? "label" in option ? t(option.label) : option.literalLabel : String(value);
  }
  if (value === null || value === undefined) {
    return control.emptyLabel ? t(control.emptyLabel) : "";
  }
  if (control.automaticAt !== undefined && value === control.automaticAt) {
    return t("settings.value.automatic");
  }
  return control.unit ? `${value} ${t(control.unit)}` : String(value);
}

export const TIMING_BADGE: Record<
  EffectTimingClass,
  { label: MessageKey; title: MessageKey } | null
> = {
  immediate: null,
  nextLaunch: {
    label: "settings.timing.nextLaunch", title: "settings.timing.nextLaunchTitle",
  },
  nextOpenOrGenerate: {
    label: "settings.timing.nextOpenOrGenerate", title: "settings.plugins.description",
  },
  nextRun: {
    label: "settings.timing.nextRun",
    title: "settings.timing.nextRunTitle",
  },
  nextOpen: {
    label: "settings.timing.nextOpen",
    title: "settings.timing.nextOpenTitle",
  },
  nextJob: {
    label: "settings.timing.nextJob",
    title: "settings.timing.nextJobTitle",
  },
  nextAdmission: {
    label: "settings.timing.nextAdmission",
    title: "settings.timing.nextAdmissionTitle",
  },
  nextCall: {
    label: "settings.timing.nextCall",
    title: "settings.timing.nextCallTitle",
  },
};
