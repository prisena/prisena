import { defineTestPlugin } from "./completePluginTestAdapter";
import {
  BUNDLED_FORMAT_FRONTEND_MODULES,
  createFormatCapabilityStore,
} from "../src/formats/frontend";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import type { QueryRun } from "../src/types";
import { directoryWire, implementationWire, pluginWorkerWire } from "./formatCapabilityFixtures";
import { functionClass } from "./nativeHostFake";
import { mockQueryRun } from "./tabularFixtures";

/** The default complete Parquet plugin compiled into the test build. */
export const PARQUET_PROVIDER_ID = BUNDLED_PLUGINS[0]!.declaration.providerId;

/**
 * The shape the native API publishes for a plugin's Query: the one shared
 * Run, tagged with its producing plugin.
 */
export function parquetPluginRun(
  result: QueryRun,
  providerId: string = PARQUET_PROVIDER_ID,
): QueryRun {
  return Object.freeze({ ...result, providerId });
}

/** A distinct default-plugin Run with the mock Run's evidence. */
export function mockParquetPluginRun(
  runId: string,
  overrides: Partial<QueryRun> = {},
): QueryRun {
  return parquetPluginRun({ ...mockQueryRun, ...overrides, runId });
}

/**
 * Full Parquet plus a Query-less Open-only plugin under the synthetic
 * identity `parquet-second`, synced through the real store.
 */
export async function twoParquetPluginStore() {
  const full = BUNDLED_PLUGINS[0]!;
  const second = defineTestPlugin({ ...full.declaration, pluginId: "parquet-second",
    providerId: "prisena.plugin.parquet-second.v1",
    capabilities: ["open"], functionIds: ["parquet.recognize", "parquet.open"],
  }, full.frontend, { open: full.contributions.open });
  const plugins = [full, second];
  const wire = directoryWire({ implementations: plugins.flatMap((plugin, index) =>
    plugin.declaration.functionIds.map(functionId => implementationWire({
      functionId, operationKey: `${functionId}.v1`, class: functionClass(functionId),
      workerGroupId: plugin.declaration.providerId, entryReference: `plugin-entry-${index}`,
    }))) }, plugins.map((plugin, index) => pluginWorkerWire(
    plugin.declaration.pluginId, plugin.declaration.providerId, plugin.declaration.functionIds, {
      entryReference: `plugin-entry-${index}`, epochReference: `plugin-entry-${index}:1`,
    })));
  const store = createFormatCapabilityStore({
    modules: [...BUNDLED_FORMAT_FRONTEND_MODULES, second.frontend],
    read: async () => wire, listen: async () => () => {}, retry: async () => ({}),
  });
  await store.start();
  store.setDefaultPlugins({ parquet: "parquet" });
  return { store, openOnlyProvider: second.declaration.providerId };
}
