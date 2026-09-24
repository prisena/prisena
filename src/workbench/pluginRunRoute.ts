import type { PluginRunRoute, QueryResult, RunTabRoute, WorkerPresentationBinding } from "../types";
import { BUNDLED_PARQUET_PLUGINS } from "../formats/frontend/plugins.generated";
import { admitOfferedRunPages, type CompiledParquetPlugin } from "../formats/frontend/pluginCapabilities";

/** Only the accepted Run producer may address one of its declared pages. */
export function pluginRunRouteIsAdmitted(
  producer: WorkerPresentationBinding | null,
  route: PluginRunRoute,
  offeredKeys: readonly string[] | null,
  plugins: readonly CompiledParquetPlugin[] = BUNDLED_PARQUET_PLUGINS,
): boolean {
  if (producer?.workerGroupId !== route.providerId || !offeredKeys?.includes(route.key)) return false;
  const plugin = plugins.find(item => item.declaration.providerId === route.providerId);
  return plugin?.contributions.query?.pages.some(page => page.key === route.key) === true;
}

/** A complete Query plugin freezes only pages present in this delivered result. */
export function offeredPluginRunPages(
  producer: WorkerPresentationBinding | null,
  result: QueryResult,
  plugins: readonly CompiledParquetPlugin[] = BUNDLED_PARQUET_PLUGINS,
): { readonly route: RunTabRoute; readonly keys: readonly string[] } | null {
  if (!producer) return null;
  const plugin = plugins.find(item => item.declaration.providerId === producer.workerGroupId);
  const query = plugin?.contributions.query;
  if (!query) return null;
  const keys = admitOfferedRunPages(query, result);
  return {
    route: { root: "run", page: "plugin", providerId: producer.workerGroupId, key: keys[0]! },
    keys,
  };
}
