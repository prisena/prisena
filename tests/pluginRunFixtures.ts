import { defineTestParquetPlugin as defineParquetPlugin } from "./completePluginTestAdapter";
import { mockQueryResult } from "../src/mockData";
import {
  BUNDLED_FORMAT_FRONTEND_MODULES,
  createFormatCapabilityStore,
} from "../src/formats/frontend";
import { admitOfferedRunPages } from "../src/formats/frontend/pluginCapabilities";
import { parquetPluginCapabilities } from "../src/formats/frontend/parquetCapabilities";
import { BUNDLED_PARQUET_PLUGINS } from "../src/formats/frontend/plugins.generated";
import type { PluginRunSnapshot, QueryResult } from "../src/types";
import { directoryWire, formatWorkerWire, implementationWire } from "./formatCapabilityFixtures";
import { functionClass } from "./nativeHostFake";

/** The default complete Parquet plugin compiled into the test build. */
export const PARQUET_PROVIDER_ID = BUNDLED_PARQUET_PLUGINS[0]!.declaration.providerId;

/**
 * The exact shape the native API publishes for the default plugin: a common
 * Run envelope plus its private decoded result and admitted page subset.
 */
export function parquetPluginRun(
  result: QueryResult,
  providerId: string = PARQUET_PROVIDER_ID,
): PluginRunSnapshot {
  const query = parquetPluginCapabilities.query;
  if (!query) throw new Error("The default Parquet plugin was built without Query");
  return Object.freeze({
    kind: "plugin" as const,
    providerId,
    runId: result.runId,
    status: "completed" as const,
    durationMs: result.durationMs,
    sql: result.sql,
    targetBinding: result.targetBinding,
    privateResult: result,
    offeredRunPageKeys: admitOfferedRunPages(query, result),
  });
}

/** A distinct private default-plugin Run with the mock result's evidence. */
export function mockParquetPluginRun(
  runId: string,
  overrides: Partial<QueryResult> = {},
): PluginRunSnapshot {
  return parquetPluginRun({ ...mockQueryResult, ...overrides, runId });
}

/** Full Parquet plus a Query-less Open-only plugin, synced through the real store. */
export async function twoParquetPluginStore() {
  const full = BUNDLED_PARQUET_PLUGINS[0]!;
  const basic = defineParquetPlugin({ ...full.declaration, pluginId: "parquet-basic",
    providerId: "prisena.plugin.parquet-basic.v1", legacyDefault: false,
    capabilities: ["open"], functionIds: ["parquet.recognize", "parquet.open"],
  }, full.frontend, { open: full.contributions.open });
  const plugins = [full, basic];
  const wire = directoryWire({ implementations: plugins.flatMap((plugin, index) =>
    plugin.declaration.functionIds.map(functionId => implementationWire({
      functionId, operationKey: `${functionId}.v1`, class: functionClass(functionId),
      workerGroupId: plugin.declaration.providerId, entryReference: `plugin-entry-${index}`,
    }))) }, plugins.map((plugin, index) => formatWorkerWire("parquet", {
    entryId: plugin.declaration.pluginId,
    entryReference: `plugin-entry-${index}`, epochReference: `plugin-entry-${index}:1`,
    verifiedWorkerGroupId: plugin.declaration.providerId,
    expectedFunctionIds: plugin.declaration.functionIds,
    verifiedFunctionIds: plugin.declaration.functionIds,
  })));
  const store = createFormatCapabilityStore({
    modules: [...BUNDLED_FORMAT_FRONTEND_MODULES, basic.frontend],
    read: async () => wire, listen: async () => () => {}, retry: async () => ({}),
  });
  await store.start();
  store.setDefaultPlugins({ parquet: "parquet" });
  return { store, openOnlyProvider: basic.declaration.providerId };
}
