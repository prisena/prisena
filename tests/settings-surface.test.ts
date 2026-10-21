import { describe, expect, test } from "bun:test";
import {
  DEFAULT_SETTINGS_VIEW,
  SETTING_RANGES,
  WORKER_JOB_SETTINGS_CATALOG,
  type ApplicationSettingsView,
  type SettingsDomain,
} from "../src/applicationSettings";
import { editableCopy } from "../src/shared/editable";
import {
  evidenceWindowRows,
  resetEvidenceWindowRows,
  MAX_EVIDENCE_WINDOW_ROWS,
} from "../src/evidenceWindow";
import {
  formatSettingValue,
  pluginDefaultDescriptors,
  pluginQuerySettingDescriptors,
  SETTINGS_CATALOG,
  SETTINGS_DOMAINS,
  settingLabel,
  settingsCatalogForBuild,
  settingsDomainsForBuild,
  TIMING_BADGE,
} from "../src/components/settings/settingsCatalog";
import { PLUGIN_MANIFEST_CSV, PLUGIN_MANIFEST_PARQUET } from "../src/formats/frontend/manifests.generated";
import { SELECTED_PLUGIN_MANIFESTS } from "../src/buildSelection";
import { interpolate } from "../src/i18n";
import { messages as en } from "../src/i18n";
import {
  filterSettings,
  matchesSearchText,
  parseNumberField,
  type SettingsQuery,
} from "../src/components/settings/settingsSearchModel";
import { isSettingsShortcut } from "../src/components/settings/settingsShortcut";

const guarded: ReadonlySet<SettingsDomain> = new Set(
  SETTINGS_DOMAINS.filter((domain) => domain.guarded).map((domain) => domain.id),
);
const searchText = (descriptor: { id: string }) => descriptor.id;
const byId = new Map(SETTINGS_CATALOG.map((entry) => [entry.id, entry]));

describe("Settings catalog", () => {
  test("high refresh preference is a public next-launch setting in every build selection", () => {
    for (const query of [true, false]) for (const generate of [true, false]) {
      const descriptor = settingsCatalogForBuild(query, generate).find(setting => setting.id === "appearance.highRefreshRate")!;
      expect(descriptor.control.kind).toBe("boolean");
      expect(descriptor.timing).toBe("nextLaunch");
      expect(TIMING_BADGE[descriptor.timing]?.label).toBe("settings.timing.nextLaunch");
      expect(descriptor.read(DEFAULT_SETTINGS_VIEW) as unknown).toMatchObject({ value: false });
      expect(descriptor.mutate(true)).toEqual({ kind: "setHighRefreshRate", value: true });
      expect(descriptor.mutate(null)).toEqual({ kind: "setHighRefreshRate", value: null });
    }
  });
  test("Query reservation controls follow Query capability, including Generate-only builds", () => {
    for (const generate of [false, true]) {
      const ids = settingsCatalogForBuild(false, generate).map((setting) => setting.id);
      expect(ids).not.toContain("workerJobs.queryExecutionUnits");
      expect(ids).not.toContain("workerJobs.queryMemoryMib");
    }
    const queryIds = settingsCatalogForBuild(true, false).map((setting) => setting.id);
    expect(queryIds).toContain("workerJobs.queryExecutionUnits");
    expect(queryIds).toContain("workerJobs.queryMemoryMib");
    for (const key of ["queryExecutionUnits", "queryMemoryMib"]) {
      expect(WORKER_JOB_SETTINGS_CATALOG.settings.find((setting) => setting.key === key)?.default).toBeNull();
    }
    expect(WORKER_JOB_SETTINGS_CATALOG.settings).toHaveLength(24);
  });
  test("a Query-off build hides public Query controls without changing the persisted catalog", () => {
    const reducedDomains = settingsDomainsForBuild(false).map((domain) => domain.id);
    const reducedIds = settingsCatalogForBuild(false, true).map((descriptor) => descriptor.id);
    const queryOnlyWorkerIds = WORKER_JOB_SETTINGS_CATALOG.settings
      .filter((setting) => setting.scopes.every((scope) => scope === "queryJobs"))
      .map((setting) => `workerJobs.${setting.key}`);

    expect(queryOnlyWorkerIds).toEqual([
      "workerJobs.queryConcurrency",
      "workerJobs.queryExecutionSeconds",
      "workerJobs.queryExecutionUnits",
      "workerJobs.queryMemoryMib",
      "workerJobs.resultBatchSummaries",
      "workerJobs.resultCellCharacters",
      "workerJobs.resultRows",
      "workerJobs.runMetricsMib",
      "workerJobs.stagedEvidenceMib",
    ]);
    expect(reducedDomains).not.toContain("queryEngine");
    expect(reducedIds.some((id) => id.startsWith("queryEngine."))).toBe(false);
    for (const id of queryOnlyWorkerIds) expect(reducedIds).not.toContain(id);
    expect(reducedIds).toContain("workerJobs.resultPayloadMib");
    expect(reducedIds).toContain("workerJobs.openConcurrency");
    expect(reducedIds).toContain("workerJobs.generateConcurrency");
    expect(WORKER_JOB_SETTINGS_CATALOG.settings).toHaveLength(24);
    expect(settingsCatalogForBuild(true, true).map((descriptor) => descriptor.id)).toEqual(
      SETTINGS_CATALOG.map((descriptor) => descriptor.id),
    );
  });

  test("an inspection-only build omits Query and Generate controls but retains shared Job settings", () => {
    const reducedIds = settingsCatalogForBuild(false, false).map((descriptor) => descriptor.id);
    for (const setting of WORKER_JOB_SETTINGS_CATALOG.settings) {
      const selected = setting.scopes.some((scope) =>
        scope !== "queryJobs" && scope !== "generateJobs");
      expect(reducedIds.includes(`workerJobs.${setting.key}`)).toBe(selected);
    }
    expect(reducedIds).toContain("workerJobs.resultPayloadMib");
    expect(reducedIds).toContain("workerJobs.unclaimedResultSeconds");
  });

  test("Generate-off alone retains public Query controls", () => {
    const reducedIds = settingsCatalogForBuild(true, false).map((descriptor) => descriptor.id);
    expect(reducedIds).toContain("queryEngine.batchSize");
    expect(reducedIds).toContain("workerJobs.queryConcurrency");
    expect(reducedIds).not.toContain("workerJobs.generateConcurrency");
    expect(reducedIds).not.toContain("workerJobs.generateExecutionSeconds");
  });

  test("every admitted setting is registered exactly once", () => {
    const ids = SETTINGS_CATALOG.map((descriptor) => descriptor.id);
    expect(new Set(ids).size).toBe(ids.length);
    expect(ids.slice(0, 14)).toEqual([
      "appearance.mode",
      "appearance.codeTheme",
      "appearance.highRefreshRate",
      "queryEngine.memoryLimitMib",
      "queryEngine.diskSpill",
      "queryEngine.executorThreads",
      "queryEngine.targetPartitions",
      "queryEngine.batchSize",
      "queryEngine.parquetPushdownFilters",
      "openBudget.sessionRetainedMib",
      "openBudget.processRetainedMib",
      "openBudget.processSessions",
      "openBudget.openDeadlineSeconds",
      "evidence.windowRows",
    ]);
    // One whole-plugin default per built format, in `open.order`.
    const defaults = [...new Set(SELECTED_PLUGIN_MANIFESTS.map(manifest => `pluginDefaults.${manifest.formatId}`))];
    expect(ids.slice(14, 14 + defaults.length)).toEqual(defaults);
    expect(ids.slice(14 + defaults.length)).toEqual(
      WORKER_JOB_SETTINGS_CATALOG.settings.map(
        (setting) => `workerJobs.${setting.key}`,
      ),
    );
    expect(
      WORKER_JOB_SETTINGS_CATALOG.settings.every(
        (setting) => setting.scopes.length > 0,
      ),
    ).toBe(true);
    expect(WORKER_JOB_SETTINGS_CATALOG.constraints).toEqual([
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
        // ADR-0183: one Run at its full metrics budget always fits.
        id: "run-metrics-fit-staged-evidence",
        kind: "lessThanOrEqual",
        leftKey: "runMetricsMib",
        rightKey: "stagedEvidenceMib",
        margin: 16,
      },
    ]);
  });

  test("high refresh needs a restart while the other appearance settings remain immediate", () => {
    for (const descriptor of SETTINGS_CATALOG) {
      if (descriptor.id === "appearance.highRefreshRate") {
        expect(descriptor.timing).toBe("nextLaunch");
        expect(TIMING_BADGE[descriptor.timing]).not.toBeNull();
      } else if (descriptor.domain === "appearance") {
        expect(descriptor.timing).toBe("immediate");
        expect(TIMING_BADGE[descriptor.timing]).toBeNull();
      } else if (descriptor.domain === "queryEngine") {
        expect(descriptor.timing).toBe("nextRun");
      } else if (descriptor.domain === "pluginDefaults") {
        expect(descriptor.timing).toBe("nextOpenOrGenerate");
      } else if (descriptor.id.startsWith("workerJobs.")) {
        expect(["nextJob", "nextAdmission", "nextCall"]).toContain(
          descriptor.timing,
        );
      } else {
        expect(descriptor.timing).toBe("nextOpen");
      }
    }
  });

  test("every descriptor reads a projection out of the default view", () => {
    for (const descriptor of SETTINGS_CATALOG) {
      const projection = descriptor.read(DEFAULT_SETTINGS_VIEW);
      expect(projection.modified).toBe(false);
      expect(projection.value).toEqual(projection.default);
    }
  });

  test("resetting a setting maps to the default-restoring mutation", () => {
    for (const descriptor of SETTINGS_CATALOG) {
      const mutation = descriptor.mutate(null);
      expect(mutation.kind).not.toBe("resetDomain");
      if (mutation.kind !== "resetDomain") {
        expect(mutation.value).toBeNull();
      }
    }
  });

  test("each format's plugin default names its format and offers that format's plugins", () => {
    const t = (key: keyof typeof en, params?: Record<string, string | number>) => interpolate(en[key], params);
    const second = Object.freeze({
      ...PLUGIN_MANIFEST_PARQUET,
      id: "parquet-second",
      providerId: "prisena.plugin.parquet-second.v1",
      open: Object.freeze({ ...PLUGIN_MANIFEST_PARQUET.open, order: 40 }),
    }) as unknown as typeof PLUGIN_MANIFEST_PARQUET;
    const [parquet, csv] = pluginDefaultDescriptors([PLUGIN_MANIFEST_PARQUET, PLUGIN_MANIFEST_CSV, second]);
    expect(parquet!.id).toBe("pluginDefaults.parquet");
    expect(settingLabel(parquet!, t)).toBe("Default plugin for Parquet file");
    expect(settingLabel(csv!, t)).toBe("Default plugin for CSV file");
    expect(parquet!.control).toEqual({
      kind: "enum",
      options: [{ value: "parquet", literalLabel: "parquet" }, { value: "parquet-second", literalLabel: "parquet-second" }],
    });
    expect(parquet!.mutate("parquet-second")).toEqual({ kind: "setPluginDefault", formatId: "parquet", value: "parquet-second" });
    expect(csv!.mutate(null)).toEqual({ kind: "setPluginDefault", formatId: "csv", value: null });
    // A format the Host describes no plugin of has no projection and no row.
    const parquetOnly = editableCopy(DEFAULT_SETTINGS_VIEW);
    for (const format of Object.keys(parquetOnly.pluginDefaults)) {
      if (format !== "parquet") delete parquetOnly.pluginDefaults[format];
    }
    expect(parquet!.present?.(parquetOnly)).toBe(true);
    expect(csv!.present?.(parquetOnly)).toBe(false);
    const rows = filterSettings(SETTINGS_CATALOG, parquetOnly, { text: "", modifiedOnly: false, category: "pluginDefaults" },
      guarded, new Set(), searchText);
    expect(rows.visible.map((entry) => entry.id)).toEqual(["pluginDefaults.parquet"]);
    expect(parquet!.read(DEFAULT_SETTINGS_VIEW) as unknown).toEqual({ value: "parquet", modified: false, default: "parquet" });
  });

  test("system appearance maps to the unset default rather than a stored value", () => {
    const descriptor = SETTINGS_CATALOG[0]!;
    expect(descriptor.mutate("system")).toEqual({
      kind: "setAppearanceMode",
      value: null,
    });
    expect(descriptor.mutate("dark")).toEqual({
      kind: "setAppearanceMode",
      value: "dark",
    });
  });

  test("the mandatory scope disclosures stay attached to their settings", () => {
    expect(byId.get("queryEngine.parquetPushdownFilters")?.scopeNote).toBe(
      "settings.queryEngine.parquetPushdownNote",
    );
    expect(byId.get("queryEngine.diskSpill")?.scopeNote).toBe(
      "settings.queryEngine.diskSpillNote",
    );
  });

  test("a plugin's Query switch comes from its declaration", () => {
    const [pushdown] = PLUGIN_MANIFEST_PARQUET.querySettings;
    const [descriptor] = pluginQuerySettingDescriptors([pushdown]);
    expect(descriptor!.id).toBe("queryEngine.parquetPushdownFilters");
    expect(descriptor!.engineKey).toBe("datafusion.execution.parquet.pushdown_filters");
    expect(descriptor!.label).toBe(pushdown.label);
    expect(descriptor!.control).toEqual({ kind: "boolean" });
    expect(descriptor!.mutate(true)).toEqual({ kind: "setPluginQuerySetting", key: "parquetPushdownFilters", value: true });
    // The Host's view stores only a modified switch; its default is the declaration's.
    const stored = editableCopy(DEFAULT_SETTINGS_VIEW);
    stored.queryEngine.pluginSettings = { parquetPushdownFilters: true };
    expect(descriptor!.read(DEFAULT_SETTINGS_VIEW) as unknown).toEqual({ value: false, modified: false, default: false });
    expect(descriptor!.read(stored) as unknown).toEqual({ value: true, modified: true, default: false });
    // A plugin that declares none adds no row, and a build without Query presents none.
    expect(PLUGIN_MANIFEST_CSV.querySettings).toEqual([]);
    expect(settingsCatalogForBuild(false, true).map((entry) => entry.id))
      .not.toContain("queryEngine.parquetPushdownFilters");
  });
});

describe("Stated default values", () => {
  // A stated default must read as the same thing the control offers, so the
  // user can recognise what "Restore" would put back.
  const t = (key: keyof typeof en, values?: Record<string, string | number>) =>
    interpolate(en[key], values);
  const format = (id: string, value: unknown) =>
    formatSettingValue(byId.get(id)!, value, t);

  test("renders an absent bound as its empty label rather than a blank", () => {
    expect(format("queryEngine.memoryLimitMib", null)).toBe("Unlimited");
    expect(format("queryEngine.memoryLimitMib", 2048)).toBe("2048 MiB");
  });

  test("renders the engine's automatic choice by name, not as a bare zero", () => {
    expect(format("queryEngine.targetPartitions", 0)).toBe("Automatic");
    expect(format("queryEngine.targetPartitions", 4)).toBe("4");
  });

  test("renders booleans and enums with their control's own wording", () => {
    expect(format("queryEngine.diskSpill", true)).toBe("On");
    expect(format("queryEngine.diskSpill", false)).toBe("Off");
    expect(format("appearance.mode", "system")).toBe("System");
    expect(format("appearance.mode", "dark")).toBe("Dark");
  });

  test("carries the unit for every bounded numeric setting", () => {
    expect(format("queryEngine.batchSize", 8192)).toBe("8192 rows");
    expect(format("openBudget.sessionRetainedMib", 256)).toBe("256 MiB");
    expect(format("openBudget.openDeadlineSeconds", 60)).toBe("60 s");
    expect(format("openBudget.processSessions", 32)).toBe("32");
  });

  test("every registered default renders as non-empty text", () => {
    for (const descriptor of SETTINGS_CATALOG) {
      const projected = descriptor.read(DEFAULT_SETTINGS_VIEW);
      expect(formatSettingValue(descriptor, projected.default, t)).not.toBe("");
    }
  });
});

describe("Settings search model", () => {
  /** Filters the whole catalog; each query field left out keeps its resting value. */
  const filter = (
    query: Partial<SettingsQuery>,
    view: ApplicationSettingsView = DEFAULT_SETTINGS_VIEW,
    revealed: ReadonlySet<SettingsDomain> = new Set(),
  ) => filterSettings(
    SETTINGS_CATALOG,
    view,
    { text: "", modifiedOnly: false, category: "all", ...query },
    guarded,
    revealed,
    searchText,
  );

  test("requires every search term to match", () => {
    expect(matchesSearchText("queryEngine.batchSize Batch size", "batch")).toBe(true);
    expect(matchesSearchText("queryEngine.batchSize Batch size", "batch size")).toBe(true);
    expect(matchesSearchText("queryEngine.batchSize Batch size", "batch memory")).toBe(false);
    expect(matchesSearchText("anything", "   ")).toBe(true);
  });

  test("a closed guard reports the matches it withholds", () => {
    const result = filter({ text: "openBudget" });
    expect(result.matched).toHaveLength(4);
    expect(result.visible).toHaveLength(0);
    expect(result.hiddenByGuard).toBe(4);
    expect(result.searching).toBe(true);
  });

  test("revealing the guarded domain shows its rows", () => {
    const result = filter({}, DEFAULT_SETTINGS_VIEW, new Set<SettingsDomain>(["openBudget"]));
    expect(result.visible).toHaveLength(SETTINGS_CATALOG.length);
    expect(result.hiddenByGuard).toBe(0);
    expect(result.searching).toBe(false);
  });

  test("the modified filter hides every unstored setting", () => {
    const view = editableCopy(DEFAULT_SETTINGS_VIEW);
    view.queryEngine.batchSize.modified = true;
    const result = filter({ modifiedOnly: true }, view);
    expect(result.visible.map((entry) => entry.id)).toEqual([
      "queryEngine.batchSize",
    ]);
  });

  test("a category narrows the list to one domain", () => {
    const result = filter({ category: "appearance" });
    expect(result.visible.map((entry) => entry.id)).toEqual([
      "appearance.mode",
      "appearance.codeTheme",
      "appearance.highRefreshRate",
    ]);
  });
});

describe("Number field parsing", () => {
  const bounded = { min: 512, max: 65536, allowEmpty: false };
  const nullable = { min: 256, max: null, allowEmpty: true };
  const small = { min: 0, max: 64, allowEmpty: false };

  test("rejects an out-of-range value rather than clamping it", () => {
    expect(parseNumberField("64", bounded))
      .toEqual({ ok: false, error: { kind: "between", min: 512, max: 65536 } });
    expect(parseNumberField("128", nullable))
      .toEqual({ ok: false, error: { kind: "atLeast", min: 256 } });
  });

  test("accepts an in-range whole number", () => {
    expect(parseNumberField(" 2048 ", bounded)).toEqual({ ok: true, value: 2048 });
  });

  test("empty means the default only where the field is nullable", () => {
    expect(parseNumberField("", nullable)).toEqual({ ok: true, value: null });
    expect(parseNumberField("", bounded).ok).toBe(false);
  });

  test("refuses fractional and non-numeric drafts", () => {
    expect(parseNumberField("2.5", small).ok).toBe(false);
    expect(parseNumberField("1e3", small).ok).toBe(false);
    expect(parseNumberField("abc", small).ok).toBe(false);
  });
});

describe("Settings shortcut", () => {
  test("matches only an unmodified command-comma", () => {
    const base = { altKey: false, ctrlKey: false, metaKey: true, shiftKey: false, key: "," };
    expect(isSettingsShortcut(base)).toBe(true);
    expect(isSettingsShortcut({ ...base, shiftKey: true })).toBe(false);
    expect(isSettingsShortcut({ ...base, altKey: true })).toBe(false);
    expect(isSettingsShortcut({ ...base, ctrlKey: true })).toBe(false);
    expect(isSettingsShortcut({ ...base, metaKey: false })).toBe(false);
    expect(isSettingsShortcut({ ...base, key: "." })).toBe(false);
  });
});

describe("Evidence window length", () => {
  test("defaults to fifty rows and is offered as an editable setting", () => {
    const projection = DEFAULT_SETTINGS_VIEW.evidence.windowRows;
    expect(projection.value).toBe(50);
    expect(projection.default).toBe(50);

    expect(byId.get("evidence.windowRows")?.control).toEqual({
      kind: "number",
      min: SETTING_RANGES.windowRows.min,
      max: SETTING_RANGES.windowRows.max,
      unit: "settings.unit.rows",
    });
  });

  test("the readers' window follows the registered default, not a second copy of it", () => {
    // Three modules used to hard-code 100 apiece. The point of the setting is
    // that there is now one answer, so the guard is that they agree rather than
    // that any of them says a particular number.
    resetEvidenceWindowRows();
    expect(evidenceWindowRows()).toBe(
      DEFAULT_SETTINGS_VIEW.evidence.windowRows.value,
    );
  });

  test("a window may not be committed outside what the readers accept", () => {
    // The floor stops a window that pages more than it shows; the ceiling is
    // the bound the bounded readers already refuse to exceed per request.
    expect(SETTING_RANGES.windowRows.min).toBe(10);
    expect(SETTING_RANGES.windowRows.max).toBe(MAX_EVIDENCE_WINDOW_ROWS);
  });
});
