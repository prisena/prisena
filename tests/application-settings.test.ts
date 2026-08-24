import { beforeEach, describe, expect, test } from "bun:test";
import {
  applyApplicationSettingsMutation,
  connectApplicationSettingsChanges,
  DEFAULT_SETTINGS_VIEW,
  readApplicationSettings,
  resetBrowserMockSettings,
  SettingsMutationError,
  type ApplicationSettingsView,
} from "../src/applicationSettings";

// These exercise the Browser Mock contract only. They are never evidence that
// the native settings document behaves the same way.
describe("Application settings (Browser Mock)", () => {
  beforeEach(() => {
    resetBrowserMockSettings();
  });

  test("starts at the registered defaults with nothing modified", async () => {
    const view = await readApplicationSettings();
    expect(view).toEqual(DEFAULT_SETTINGS_VIEW);
    expect(view.queryEngine.batchSize.value).toBe(8192);
    expect(view.queryEngine.batchSize.modified).toBe(false);
    expect(view.queryEngine.memoryLimitMib.value).toBeNull();
    expect(view.openBudget.processSessions.value).toBe(32);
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
    const unlisten = await connectApplicationSettingsChanges((view) => {
      received.push(view);
    });

    await applyApplicationSettingsMutation(0, {
      kind: "setAppearanceMode",
      value: "light",
    });
    expect(received).toHaveLength(1);
    expect(received[0]!.appearance.mode.value).toBe("light");

    unlisten();
    await applyApplicationSettingsMutation(1, {
      kind: "setAppearanceMode",
      value: "dark",
    });
    expect(received).toHaveLength(1);
  });
});
