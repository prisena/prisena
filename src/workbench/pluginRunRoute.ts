import type { PluginRunRoute, RetainedRun, RunTabRoute, TargetKind, WorkerPresentationBinding } from "../types";
import { BUNDLED_PARQUET_PLUGINS } from "../formats/frontend/plugins.generated";
import { admitOfferedRunPages, type CompiledParquetPlugin } from "../formats/frontend/pluginCapabilities";
import { isPluginRunSnapshot } from "./pluginRunSlot";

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

/**
 * How one delivered Run may enter the Workspace. A complete plugin publishes
 * only its own private snapshot with the exact page subset it offered for
 * that result. A development-format Session has no compiled complete plugin
 * for its target kind, so it keeps the V1 result and fixed Run pages.
 */
export type RunPublicationAdmission =
  | { readonly kind: "legacy" }
  | { readonly kind: "plugin"; readonly route: RunTabRoute; readonly keys: readonly string[] }
  | { readonly kind: "refused" };

const LEGACY_RUN: RunPublicationAdmission = Object.freeze({ kind: "legacy" });
const REFUSED_RUN: RunPublicationAdmission = Object.freeze({ kind: "refused" });

export function admitRunPublication(
  producer: WorkerPresentationBinding | null,
  run: RetainedRun,
  targetKind: TargetKind,
  plugins: readonly CompiledParquetPlugin[] = BUNDLED_PARQUET_PLUGINS,
): RunPublicationAdmission {
  // A complete plugin owns Runs only for its own target kind; any other
  // Session keeps its development-format result and fixed Run pages.
  const plugin = producer
    ? plugins.find(item => item.declaration.providerId === producer.workerGroupId
      && item.declaration.targetKind === targetKind)
    : undefined;
  if (!producer || !plugin) return isPluginRunSnapshot(run) ? REFUSED_RUN : LEGACY_RUN;
  // A Query-less plugin has no Run to show, and a complete plugin never hands
  // the Workbench a shared result or another producer's snapshot.
  const query = plugin.contributions.query;
  if (!query || !isPluginRunSnapshot(run) || run.providerId !== producer.workerGroupId) {
    return REFUSED_RUN;
  }
  let offered: readonly string[];
  try {
    offered = admitOfferedRunPages(query, run.privateResult);
  } catch {
    return REFUSED_RUN;
  }
  const keys = run.offeredRunPageKeys;
  if (keys.length !== offered.length || keys.some((key, index) => key !== offered[index])) {
    return REFUSED_RUN;
  }
  return Object.freeze({
    kind: "plugin",
    route: Object.freeze({ root: "run", page: "plugin", providerId: producer.workerGroupId, key: keys[0]! }),
    keys,
  });
}
