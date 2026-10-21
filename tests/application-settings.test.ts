import { beforeEach, describe, expect, test } from "bun:test";
import {
  applyApplicationSettingsMutation,
  connectApplicationSettingsChanges,
  decodeApplicationSettingsView,
  DEFAULT_SETTINGS_VIEW,
  readApplicationSettings,
  resetBrowserMockSettings,
  SettingsMutationError,
  type ApplicationSettingsView,
} from "../src/applicationSettings";
import { editableCopy } from "../src/shared/editable";
import { refreshPolicyChanges } from "../src/refreshPolicy";
import { SELECTED_PLUGIN_MANIFESTS } from "../src/buildSelection";

// These exercise the Browser Mock contract only. They are never evidence that
// the native settings document behaves the same way.
describe("Application settings (Browser Mock)", () => {
  beforeEach(() => {
    resetBrowserMockSettings();
  });

  test("saving high refresh broadcasts the preference without claiming live application or native support", async () => {
    let invalidations = 0;
    const seen: ApplicationSettingsView[] = [];
    const stopPolicy = refreshPolicyChanges.subscribe(() => { invalidations += 1; });
    const stopSettings = await connectApplicationSettingsChanges(view => seen.push(view));
    try {
      const initial = await readApplicationSettings();
      expect(initial.appearance.highRefreshRate.value).toBe(false);
      expect(initial.appearance.highRefreshRateApplication).toBe("unavailable");
      expect(invalidations).toBe(1); // Startup may already have sampled a different cadence.
      const enabled = await applyApplicationSettingsMutation(initial.documentRevision, { kind: "setHighRefreshRate", value: true });
      expect(enabled.appearance.highRefreshRate).toEqual({ value: true, default: false, modified: true });
      expect(enabled.appearance.highRefreshRateApplication).toBe("unavailable");
      expect(seen.at(-1)?.appearance.highRefreshRate.value).toBe(true);
      expect(invalidations).toBe(1);
      await readApplicationSettings();
      await applyApplicationSettingsMutation(enabled.documentRevision, { kind: "setHighRefreshRate", value: true });
      expect(invalidations).toBe(1);
      const reset = await applyApplicationSettingsMutation(enabled.documentRevision, { kind: "resetDomain", domain: "appearance" });
      expect(reset.appearance.highRefreshRate).toEqual({ value: false, default: false, modified: false });
      expect(reset.appearance.highRefreshRateApplication).toBe("unavailable");
      expect(invalidations).toBe(1);
    } finally { stopPolicy(); stopSettings(); }
  });

  test("high refresh application is a closed snapshot and projection coherence is validated", () => {
    for (const state of ["pending", "applied", "restartRequired", "unavailable", "failed"] as const) {
      const view = editableCopy(DEFAULT_SETTINGS_VIEW);
      view.appearance.highRefreshRateApplication = state;
      expect(decodeApplicationSettingsView(view).appearance.highRefreshRateApplication).toBe(state);
    }
    expect(() => decodeApplicationSettingsView({ ...DEFAULT_SETTINGS_VIEW, appearance: {
      ...DEFAULT_SETTINGS_VIEW.appearance, highRefreshRateApplication: "120fps",
    } })).toThrow();
    const invalid = editableCopy(DEFAULT_SETTINGS_VIEW);
    invalid.appearance.highRefreshRate.default = true;
    expect(() => decodeApplicationSettingsView(invalid)).toThrow("highRefreshRateProjectionInvalid");
  });

  test("Worker resource limits default to unlimited and reject invalid values without clamping", async () => {
    expect((await readApplicationSettings()).workerJobs.queryMemoryMib.value).toBeNull();
    expect((await readApplicationSettings()).workerJobs.queryExecutionUnits.value).toBeNull();
    for (const mutation of [
      { kind: "setWorkerQueryMemoryMib" as const, value: 256 },
      { kind: "setWorkerQueryExecutionUnits" as const, value: 4 },
    ]) await applyApplicationSettingsMutation((await readApplicationSettings()).documentRevision, mutation);
    for (const mutation of [
      { kind: "setWorkerQueryMemoryMib" as const, value: 255 },
      { kind: "setWorkerQueryMemoryMib" as const, value: 65537 },
      { kind: "setWorkerQueryExecutionUnits" as const, value: 0 },
      { kind: "setWorkerQueryExecutionUnits" as const, value: 257 },
      { kind: "setWorkerQueryExecutionUnits" as const, value: 2.5 },
    ]) await expect(applyApplicationSettingsMutation((await readApplicationSettings()).documentRevision, mutation)).rejects.toThrow();
    const reset = await applyApplicationSettingsMutation((await readApplicationSettings()).documentRevision, { kind: "resetDomain", domain: "openBudget" });
    expect(reset.workerJobs.queryMemoryMib.modified).toBe(false);
    expect(reset.workerJobs.queryExecutionUnits.value).toBeNull();
  });

  test("resource readings bind to the current document and exact producer, unknown is not zero", () => {
    const view = editableCopy(DEFAULT_SETTINGS_VIEW);
    view.workerJobs.queryResources = [{
      worker: { workerGroupId: "worker-parquet", entryReference: "entry-1", epochReference: "epoch-1" },
      readDocumentRevision: 0,
      status: { cohortId: "query-cohort-0", targetRevision: "settings-0", effectiveRevision: "settings-0",
        targetMemoryMib: null, effectiveMemoryMib: null, targetExecutionUnits: null, effectiveExecutionUnits: null,
        drainingQueries: 0, executionUnitsInUse: 0, memoryReservedBytes: 0, memoryPeakBytes: 0,
        overcommitted: false, accountingFault: false, readingSequence: 1 },
    }];
    expect(decodeApplicationSettingsView(view)).toEqual(view);
    for (const change of [
      { targetRevision: "settings-1" }, { readingSequence: 0 }, { overcommitted: true },
      { drainingQueries: 1 }, { memoryReservedBytes: 1 }, { accountingFault: true },
    ]) {
      const invalid = editableCopy(view);
      Object.assign(invalid.workerJobs.queryResources[0]!.status!, change);
      expect(() => decodeApplicationSettingsView(invalid)).toThrow();
    }
    const duplicate = editableCopy(view);
    duplicate.workerJobs.queryResources.push(duplicate.workerJobs.queryResources[0]!);
    expect(() => decodeApplicationSettingsView(duplicate)).toThrow();
    const unknown = editableCopy(view);
    unknown.workerJobs.queryResources[0]!.status = null;
    unknown.workerJobs.queryResources[0]!.readDocumentRevision = null;
    expect(decodeApplicationSettingsView(unknown).workerJobs.queryResources[0]!.status).toBeNull();
  });

  test("executor threads are bounded and apply to the next Run", async () => {
    const mutateApplicationSettings = async (mutation: Parameters<typeof applyApplicationSettingsMutation>[1]) =>
      applyApplicationSettingsMutation((await readApplicationSettings()).documentRevision, mutation);
    const view = await mutateApplicationSettings({ kind: "setExecutorThreads", value: 4 });
    expect(view.queryEngine.executorThreads.value).toBe(4);
    expect(view.queryEngine.executorThreads.modified).toBe(true);
    for (const value of [0, 17]) {
      await expect(mutateApplicationSettings({ kind: "setExecutorThreads", value })).rejects.toThrow();
    }
    const reset = await mutateApplicationSettings({ kind: "setExecutorThreads", value: 1 });
    expect(reset.queryEngine.executorThreads).toEqual({ value: 1, default: 1, modified: false });
  });

  test("starts at the registered defaults with nothing modified", async () => {
    const view = await readApplicationSettings();
    expect(view).toEqual(DEFAULT_SETTINGS_VIEW);
    expect(view.queryEngine.batchSize.value).toBe(8192);
    expect(view.queryEngine.batchSize.modified).toBe(false);
    expect(view.queryEngine.memoryLimitMib.value).toBeNull();
    expect(view.openBudget.processSessions.value).toBe(32);
    expect(view.workerJobs.queryExecutionSeconds.value).toBeNull();
    expect(view.workerJobs.generateExecutionSeconds.value).toBeNull();
    expect(view.workerJobs.catalog.settings).toHaveLength(24);
  });

  test("marks a stored field modified and bumps the revision", async () => {
    const view = await applyApplicationSettingsMutation(0, {
      kind: "setBatchSize",
      value: 1024,
    });
    expect(view.documentRevision).toBe(1);
    expect(view.queryEngine.batchSize.value).toBe(1024);
    expect(view.queryEngine.batchSize.modified).toBe(true);
    expect(view.queryEngine.batchSize.default).toBe(8192);
  });

  test("committing the default unsets the field", async () => {
    const first = await applyApplicationSettingsMutation(0, {
      kind: "setBatchSize",
      value: 1024,
    });
    const second = await applyApplicationSettingsMutation(first.documentRevision, {
      kind: "setBatchSize",
      value: 8192,
    });
    expect(second.queryEngine.batchSize.modified).toBe(false);
    expect(second.queryEngine.batchSize.value).toBe(8192);
  });

  test("an unlimited memory limit is the unmodified default", async () => {
    const bounded = await applyApplicationSettingsMutation(0, {
      kind: "setMemoryLimitMib",
      value: 2048,
    });
    expect(bounded.queryEngine.memoryLimitMib.modified).toBe(true);

    const unlimited = await applyApplicationSettingsMutation(
      bounded.documentRevision,
      { kind: "setMemoryLimitMib", value: null },
    );
    expect(unlimited.queryEngine.memoryLimitMib.value).toBeNull();
    expect(unlimited.queryEngine.memoryLimitMib.modified).toBe(false);
  });

  test("rejects an out-of-range value rather than clamping it", async () => {
    const failure = applyApplicationSettingsMutation(0, {
      kind: "setBatchSize",
      value: 8,
    });
    await expect(failure).rejects.toThrow(SettingsMutationError);

    const view = await readApplicationSettings();
    expect(view.documentRevision).toBe(0);
    expect(view.queryEngine.batchSize.value).toBe(8192);
  });

  test("rejects a process pool smaller than one Session's retention", async () => {
    const session = await applyApplicationSettingsMutation(0, {
      kind: "setSessionRetainedMib",
      value: 512,
    });
    const failure = applyApplicationSettingsMutation(session.documentRevision, {
      kind: "setProcessRetainedMib",
      value: 256,
    });
    await expect(failure).rejects.toThrow(SettingsMutationError);
  });

  test("refuses a session retention the open budget policy cannot honor", async () => {
    // The policy's fixed per-Parquet-subject retention is the floor and its
    // fixed attempt high-water mark is the ceiling; the surface stops there.
    await expect(
      applyApplicationSettingsMutation(0, {
        kind: "setSessionRetainedMib",
        value: 64,
      }),
    ).rejects.toThrow(SettingsMutationError);
    await expect(
      applyApplicationSettingsMutation(0, {
        kind: "setSessionRetainedMib",
        value: 1024,
      }),
    ).rejects.toThrow(SettingsMutationError);
  });

  test("refuses a stale writer and reports it as recoverable", async () => {
    await applyApplicationSettingsMutation(0, {
      kind: "setAppearanceMode",
      value: "dark",
    });

    try {
      await applyApplicationSettingsMutation(0, {
        kind: "setAppearanceMode",
        value: "light",
      });
      throw new Error("a stale writer must be refused");
    } catch (error) {
      expect(error).toBeInstanceOf(SettingsMutationError);
      expect((error as SettingsMutationError).stale).toBe(true);
    }

    const view = await readApplicationSettings();
    expect(view.appearance.mode.value).toBe("dark");
  });

  test("resetting a domain clears only its own fields", async () => {
    const appearance = await applyApplicationSettingsMutation(0, {
      kind: "setAppearanceMode",
      value: "dark",
    });
    const engine = await applyApplicationSettingsMutation(
      appearance.documentRevision,
      { kind: "setTargetPartitions", value: 4 },
    );

    const reset = await applyApplicationSettingsMutation(engine.documentRevision, {
      kind: "resetDomain",
      domain: "queryEngine",
    });
    expect(reset.queryEngine.targetPartitions.modified).toBe(false);
    expect(reset.queryEngine.targetPartitions.value).toBe(0);
    expect(reset.appearance.mode.value).toBe("dark");
    expect(reset.appearance.mode.modified).toBe(true);
  });

  test("routes every committed change to subscribers", async () => {
    const received: ApplicationSettingsView[] = [];
    const receivedBySecondWindow: ApplicationSettingsView[] = [];
    const unlisten = await connectApplicationSettingsChanges((view) => {
      received.push(view);
    });
    const unlistenSecond = await connectApplicationSettingsChanges((view) => {
      receivedBySecondWindow.push(view);
    });

    await applyApplicationSettingsMutation(0, {
      kind: "setAppearanceMode",
      value: "light",
    });
    expect(received).toHaveLength(1);
    expect(receivedBySecondWindow).toHaveLength(1);
    expect(received[0]!.appearance.mode.value).toBe("light");

    unlisten();
    await applyApplicationSettingsMutation(1, {
      kind: "setAppearanceMode",
      value: "dark",
    });
    expect(received).toHaveLength(1);
    expect(receivedBySecondWindow).toHaveLength(2);
    unlistenSecond();
  });

  test("strictly decodes native settings and exposes applied or pending policy state", () => {
    expect(decodeApplicationSettingsView(DEFAULT_SETTINGS_VIEW)).toEqual(
      DEFAULT_SETTINGS_VIEW,
    );
    const pending = editableCopy(DEFAULT_SETTINGS_VIEW);
    pending.documentRevision = 2;
    pending.workerJobs.application = {
      catalogState: "verified",
      policyState: "pending",
      appliedDocumentRevision: 1,
      constraint: "acknowledgementTimedOut",
    };
    expect(
      decodeApplicationSettingsView(pending).workerJobs.application,
    ).toEqual(pending.workerJobs.application);
    pending.workerJobs.application.appliedDocumentRevision = 2;
    pending.workerJobs.application.constraint = "workerUnavailable";
    expect(
      decodeApplicationSettingsView(pending).workerJobs.application.policyState,
    ).toBe("pending");

    const unknown = structuredClone(DEFAULT_SETTINGS_VIEW) as unknown as Record<string, unknown>;
    unknown.extra = true;
    expect(() => decodeApplicationSettingsView(unknown)).toThrow(
      SettingsMutationError,
    );
    const malformed = structuredClone(DEFAULT_SETTINGS_VIEW);
    (malformed.workerJobs.resultRows as unknown as { value: unknown }).value = 1.5;
    expect(() => decodeApplicationSettingsView(malformed)).toThrow(
      SettingsMutationError,
    );
    const inconsistent = editableCopy(DEFAULT_SETTINGS_VIEW);
    inconsistent.workerJobs.application.policyState = "pending";
    expect(() => decodeApplicationSettingsView(inconsistent)).toThrow(
      SettingsMutationError,
    );
  });

  test("keeps one Run's metrics budget 16 MiB within the staged evidence pool (ADR-0183)", async () => {
    expect(DEFAULT_SETTINGS_VIEW.workerJobs.runMetricsMib).toEqual({ value: 64, modified: false, default: 64 });
    expect(DEFAULT_SETTINGS_VIEW.workerJobs.stagedEvidenceMib).toEqual({ value: 256, modified: false, default: 256 });
    expect(DEFAULT_SETTINGS_VIEW.workerJobs.runMetricsMibInEffect).toBeNull();
    expect(decodeApplicationSettingsView(DEFAULT_SETTINGS_VIEW)).toEqual(DEFAULT_SETTINGS_VIEW);
    // The smallest pool holds a budget of at most 48 MiB.
    await expect(applyApplicationSettingsMutation(0, { kind: "setWorkerStagedEvidenceMib", value: 64 }))
      .rejects.toThrow("incoherent:stagedEvidenceMib");
    const lowered = await applyApplicationSettingsMutation(0, { kind: "setWorkerRunMetricsMib", value: 48 });
    const smallest = await applyApplicationSettingsMutation(lowered.documentRevision, { kind: "setWorkerStagedEvidenceMib", value: 64 });
    expect(smallest.workerJobs.stagedEvidenceMib).toEqual({ value: 64, modified: true, default: 256 });
    await expect(applyApplicationSettingsMutation(smallest.documentRevision, { kind: "setWorkerRunMetricsMib", value: 49 }))
      .rejects.toThrow("incoherent:stagedEvidenceMib");
    const least = await applyApplicationSettingsMutation(smallest.documentRevision, { kind: "setWorkerRunMetricsMib", value: 16 });
    expect(least.workerJobs.runMetricsMib).toEqual({ value: 16, modified: true, default: 64 });
    await expect(applyApplicationSettingsMutation(least.documentRevision, { kind: "setWorkerRunMetricsMib", value: 15 }))
      .rejects.toThrow("outOfRange:runMetricsMib");
    await expect(applyApplicationSettingsMutation(least.documentRevision, { kind: "setWorkerStagedEvidenceMib", value: 63 }))
      .rejects.toThrow("outOfRange:stagedEvidenceMib");
    await expect(applyApplicationSettingsMutation(least.documentRevision, { kind: "setWorkerStagedEvidenceMib", value: 2049 }))
      .rejects.toThrow("outOfRange:stagedEvidenceMib");
    // The widest budget needs a pool of at least 528 MiB.
    const short = await applyApplicationSettingsMutation(least.documentRevision, { kind: "setWorkerStagedEvidenceMib", value: 527 });
    await expect(applyApplicationSettingsMutation(short.documentRevision, { kind: "setWorkerRunMetricsMib", value: 512 }))
      .rejects.toThrow("incoherent:stagedEvidenceMib");
    const pooled = await applyApplicationSettingsMutation(short.documentRevision, { kind: "setWorkerStagedEvidenceMib", value: 528 });
    const widest = await applyApplicationSettingsMutation(pooled.documentRevision, { kind: "setWorkerRunMetricsMib", value: 512 });
    expect(widest.workerJobs.runMetricsMib.value).toBe(512);
    expect(widest.workerJobs.stagedEvidenceMib.value).toBe(528);
    expect(widest.workerJobs.runMetricsMibInEffect).toBeNull();
    expect(decodeApplicationSettingsView(widest)).toEqual(widest);
  });

  test("restoring a default meets the same cross-field rules, as natively (ADR-0183)", async () => {
    const lowered = await applyApplicationSettingsMutation(0, { kind: "setWorkerRunMetricsMib", value: 48 });
    const smallest = await applyApplicationSettingsMutation(lowered.documentRevision, { kind: "setWorkerStagedEvidenceMib", value: 64 });
    // The 64 MiB default budget would leave the 64 MiB pool no headroom.
    await expect(applyApplicationSettingsMutation(smallest.documentRevision, { kind: "setWorkerRunMetricsMib", value: null }))
      .rejects.toThrow("incoherent:stagedEvidenceMib");
    const pooled = await applyApplicationSettingsMutation(smallest.documentRevision, { kind: "setWorkerStagedEvidenceMib", value: 528 });
    const widest = await applyApplicationSettingsMutation(pooled.documentRevision, { kind: "setWorkerRunMetricsMib", value: 512 });
    // The 256 MiB default pool would put the 512 MiB budget past it.
    await expect(applyApplicationSettingsMutation(widest.documentRevision, { kind: "setWorkerStagedEvidenceMib", value: null }))
      .rejects.toThrow("incoherent:stagedEvidenceMib");
    const restored = await applyApplicationSettingsMutation(widest.documentRevision, { kind: "setWorkerRunMetricsMib", value: null });
    expect(restored.workerJobs.runMetricsMib).toEqual({ value: 64, modified: false, default: 64 });
    const defaults = await applyApplicationSettingsMutation(restored.documentRevision, { kind: "setWorkerStagedEvidenceMib", value: null });
    expect(defaults.workerJobs.stagedEvidenceMib).toEqual({ value: 256, modified: false, default: 256 });
    // Every view the Mock published decodes as a native one would.
    for (const view of [lowered, smallest, pooled, widest, restored, defaults]) {
      expect(decodeApplicationSettingsView(view)).toEqual(view);
    }
    // The other pairs hold for a restored default too.
    const perWindow = await applyApplicationSettingsMutation(defaults.documentRevision, { kind: "setWorkerQueuedJobsPerWindow", value: 5 });
    const queue = await applyApplicationSettingsMutation(perWindow.documentRevision, { kind: "setWorkerQueuedJobs", value: 10 });
    await expect(applyApplicationSettingsMutation(queue.documentRevision, { kind: "setWorkerQueuedJobsPerWindow", value: null }))
      .rejects.toThrow("incoherent:queuedJobsPerWindow");
    const session = await applyApplicationSettingsMutation(queue.documentRevision, { kind: "setSessionRetainedMib", value: 192 });
    const processPool = await applyApplicationSettingsMutation(session.documentRevision, { kind: "setProcessRetainedMib", value: 200 });
    await expect(applyApplicationSettingsMutation(processPool.documentRevision, { kind: "setSessionRetainedMib", value: null }))
      .rejects.toThrow("incoherent:processRetainedMib");
  });

  test("reads a budget saved before the staged pool kept its headroom only with the budget Runs use (ADR-0183)", () => {
    const saved = editableCopy(DEFAULT_SETTINGS_VIEW);
    saved.workerJobs.stagedEvidenceMib = { value: 64, modified: true, default: 256 };
    // The earlier rule admitted 64 MiB beside a 64 MiB pool; the native view
    // must then state what Runs use, the pool less its 16 MiB.
    expect(() => decodeApplicationSettingsView(saved)).toThrow("workerJobProjectionIncoherent");
    saved.workerJobs.runMetricsMibInEffect = 48;
    expect(decodeApplicationSettingsView(saved).workerJobs.runMetricsMibInEffect).toBe(48);
    for (const inEffect of [47, 49, 64]) {
      saved.workerJobs.runMetricsMibInEffect = inEffect;
      expect(() => decodeApplicationSettingsView(saved)).toThrow("workerJobProjectionIncoherent");
    }
    // No statement where the saved budget fits, and none for a budget past
    // the pool, which neither rule admits.
    const fitting = editableCopy(DEFAULT_SETTINGS_VIEW);
    fitting.workerJobs.runMetricsMibInEffect = 240;
    expect(() => decodeApplicationSettingsView(fitting)).toThrow("workerJobProjectionIncoherent");
    const past = editableCopy(DEFAULT_SETTINGS_VIEW);
    past.workerJobs.runMetricsMib = { value: 128, modified: true, default: 64 };
    past.workerJobs.stagedEvidenceMib = { value: 64, modified: true, default: 256 };
    past.workerJobs.runMetricsMibInEffect = 48;
    expect(() => decodeApplicationSettingsView(past)).toThrow("workerJobProjectionIncoherent");
  });

  test("keys plugin defaults by format, unsetting the registered default and refusing an unknown format", async () => {
    // Without Vite defines each format's first plugin is selected; each is its format's default.
    expect(DEFAULT_SETTINGS_VIEW.pluginDefaults).toEqual(Object.fromEntries(
      SELECTED_PLUGIN_MANIFESTS.map(manifest => [manifest.formatId,
        { value: manifest.id, modified: false, default: manifest.id }]),
    ));
    const chosen = await applyApplicationSettingsMutation(0, {
      kind: "setPluginDefault", formatId: "parquet", value: "parquet-second",
    });
    expect(chosen.documentRevision).toBe(1);
    expect(chosen.pluginDefaults.parquet).toEqual({ value: "parquet-second", modified: true, default: "parquet" });
    expect(chosen.pluginDefaults.csv?.modified).toBe(false);
    const restored = await applyApplicationSettingsMutation(1, {
      kind: "setPluginDefault", formatId: "parquet", value: "parquet",
    });
    expect(restored.pluginDefaults.parquet).toEqual({ value: "parquet", modified: false, default: "parquet" });
    await expect(applyApplicationSettingsMutation(2, {
      kind: "setPluginDefault", formatId: "xlsx", value: "xlsx",
    })).rejects.toThrow("outOfRange:pluginDefaults");
    await expect(applyApplicationSettingsMutation(2, {
      kind: "setPluginDefault", formatId: "parquet", value: "Parquet Second",
    })).rejects.toThrow("outOfRange:pluginDefaults");

    const native = editableCopy(DEFAULT_SETTINGS_VIEW);
    expect(decodeApplicationSettingsView(native).pluginDefaults).toEqual(DEFAULT_SETTINGS_VIEW.pluginDefaults);
    const badFormat = structuredClone(DEFAULT_SETTINGS_VIEW) as unknown as { pluginDefaults: Record<string, unknown> };
    badFormat.pluginDefaults["Parquet file"] = { value: "parquet", modified: false, default: "parquet" };
    expect(() => decodeApplicationSettingsView(badFormat)).toThrow("pluginDefaultInvalid");
    const badPlugin = editableCopy(DEFAULT_SETTINGS_VIEW);
    badPlugin.pluginDefaults.parquet!.value = "Parquet";
    expect(() => decodeApplicationSettingsView(badPlugin)).toThrow(SettingsMutationError);
  });

  test("stores a declared plugin switch until it returns to its default or its domain resets", async () => {
    expect(DEFAULT_SETTINGS_VIEW.queryEngine.pluginSettings).toEqual({});
    const on = await applyApplicationSettingsMutation(0, {
      kind: "setPluginQuerySetting", key: "parquetPushdownFilters", value: true,
    });
    expect(on.documentRevision).toBe(1);
    expect(on.queryEngine.pluginSettings).toEqual({ parquetPushdownFilters: true });
    // The declared default is the absent key.
    const off = await applyApplicationSettingsMutation(1, {
      kind: "setPluginQuerySetting", key: "parquetPushdownFilters", value: false,
    });
    expect(off.queryEngine.pluginSettings).toEqual({});
    await expect(applyApplicationSettingsMutation(2, {
      kind: "setPluginQuerySetting", key: "undeclaredSwitch", value: true,
    })).rejects.toThrow("queryEngineSettingUnknown");
    const again = await applyApplicationSettingsMutation(2, {
      kind: "setPluginQuerySetting", key: "parquetPushdownFilters", value: true,
    });
    const reset = await applyApplicationSettingsMutation(again.documentRevision, {
      kind: "resetDomain", domain: "queryEngine",
    });
    expect(reset.queryEngine.pluginSettings).toEqual({});
  });

  test("validates and resets Worker Job settings with the Opening domain", async () => {
    const queue = await applyApplicationSettingsMutation(0, {
      kind: "setWorkerQueuedJobs",
      value: 40,
    });
    await expect(
      applyApplicationSettingsMutation(queue.documentRevision, {
        kind: "setWorkerQueuedJobsPerWindow",
        value: 41,
      }),
    ).rejects.toThrow(SettingsMutationError);
    const timeout = await applyApplicationSettingsMutation(
      queue.documentRevision,
      { kind: "setWorkerQueryExecutionSeconds", value: 120 },
    );
    expect(timeout.workerJobs.queryExecutionSeconds.modified).toBe(true);
    const reset = await applyApplicationSettingsMutation(timeout.documentRevision, {
      kind: "resetDomain",
      domain: "openBudget",
    });
    expect(reset.workerJobs.queuedJobs.value).toBe(64);
    expect(reset.workerJobs.queuedJobs.modified).toBe(false);
    expect(reset.workerJobs.queryExecutionSeconds.value).toBeNull();
  });
});
