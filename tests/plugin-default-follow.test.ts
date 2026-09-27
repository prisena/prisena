import { describe, expect, test } from "bun:test";
import { DEFAULT_SETTINGS_VIEW, type ApplicationSettingsView, type LocalPluginDefaultView } from "../src/applicationSettings";
import { followPluginDefaults } from "../src/formats/frontend/pluginDefaults";
import type { FormatCapabilityStore } from "../src/formats/frontend/store";

function recorder() {
  const values: Array<string | null | undefined> = [];
  const store: Pick<FormatCapabilityStore, "setDefaultPlugins"> = {
    setDefaultPlugins: (defaults) => { values.push(defaults.parquet); },
  };
  return { values, store };
}

const flush = async () => {
  for (let i = 0; i < 5; i += 1) await Promise.resolve();
};

describe("plugin default following in a second process", () => {
  test("a refused full Settings view falls back to the committed local plugin default", async () => {
    const { values, store } = recorder();
    const stop = followPluginDefaults(store, {
      connect: async () => () => {},
      readSettings: async () => { throw new Error("Connection registry is unavailable"); },
      readLocal: async () => ({ documentRevision: 4, pluginDefaults: { parquet: "parquet" } }),
    });
    await flush();
    expect(values).toEqual([null, "parquet"]);
    stop();
  });

  test("an older fallback cannot replace a newer committed settings event", async () => {
    const { values, store } = recorder();
    const listener: { onChanged?: (view: ApplicationSettingsView) => void } = {};
    let resolveLocal!: (value: LocalPluginDefaultView) => void;
    const stop = followPluginDefaults(store, {
      connect: async (handler) => { listener.onChanged = handler; return () => {}; },
      readSettings: async () => { throw new Error("Connection registry is unavailable"); },
      readLocal: () => new Promise(resolve => { resolveLocal = resolve; }),
    });
    await flush();
    if (!listener.onChanged) throw new Error("settings listener was not installed");
    listener.onChanged({ ...DEFAULT_SETTINGS_VIEW, documentRevision: 5,
      pluginDefaults: { parquet: { ...DEFAULT_SETTINGS_VIEW.pluginDefaults.parquet,
        value: "parquet-verifier" } } });
    resolveLocal({ documentRevision: 4, pluginDefaults: { parquet: "parquet" } });
    await flush();
    expect(values).toEqual([null, "parquet-verifier"]);
    stop();
  });
});
