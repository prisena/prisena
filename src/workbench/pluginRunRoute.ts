import type { PluginRunRoute, RunTabRoute, WorkerPresentationBinding } from "../types";
import { BUNDLED_PARQUET_PLUGINS } from "../formats/frontend/plugins.generated";
import type { CompiledParquetPlugin } from "../formats/frontend/pluginCapabilities";

/** Only the accepted Run producer may address one of its declared pages. */
export function pluginRunRouteIsAdmitted(
  producer: WorkerPresentationBinding | null,
  route: PluginRunRoute,
  plugins: readonly CompiledParquetPlugin[] = BUNDLED_PARQUET_PLUGINS,
): boolean {
  if (producer?.workerGroupId !== route.providerId) return false;
  const plugin = plugins.find(item => item.declaration.providerId === route.providerId);
  return plugin?.contributions.query?.pages.some(page => page.key === route.key) === true;
}

/** A complete Query plugin chooses the first declared Run page on publication. */
export function initialPluginRunRoute(
  producer: WorkerPresentationBinding | null,
  plugins: readonly CompiledParquetPlugin[] = BUNDLED_PARQUET_PLUGINS,
): RunTabRoute | null {
  if (!producer) return null;
  const plugin = plugins.find(item => item.declaration.providerId === producer.workerGroupId);
  const first = plugin?.contributions.query?.pages[0];
  return first
    ? { root: "run", page: "plugin", providerId: producer.workerGroupId, key: first.key }
    : null;
}
