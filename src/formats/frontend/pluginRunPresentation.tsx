import type { ReactNode } from "react";
import type { InspectionRoute, PluginRunRoute, PluginRunSnapshot } from "../../types";
import type { EvidenceRow } from "../../components/primitives/structureEvidence";
import type { PlanInspectorProjection } from "../../components/plan/PlanInspectorProjectionContext";
import { BUNDLED_PARQUET_PLUGINS } from "./plugins.generated";
import type { CompiledParquetPlugin, PluginRunResultView } from "./pluginCapabilities";
import type { Translate } from "./types";

/** Render exactly one delivered Run through its compiled producing plugin. */
export function renderPluginRunPage(
  run: PluginRunSnapshot,
  page: PluginRunRoute,
  tabId: string,
  onNavigate: (route: InspectionRoute) => void,
  plugins: readonly CompiledParquetPlugin[] = BUNDLED_PARQUET_PLUGINS,
): ReactNode {
  if (run.providerId !== page.providerId
    || !run.offeredRunPageKeys.includes(page.key)) {
    throw new Error("Run page is outside its producing snapshot");
  }
  const query = plugins.find(item => item.declaration.providerId === run.providerId)
    ?.contributions.query;
  if (!query?.pages.some(item => item.key === page.key)) {
    throw new Error("Run page has no compiled producing plugin");
  }
  return query.render({ page, run, tabId, onNavigate });
}

/** The Result Tool's frame belongs to the Workbench; both readings belong to the producer. */
export function renderPluginRunResult(
  run: PluginRunSnapshot,
  sourceName: string,
  tabId: string,
  scrollTop: number,
  onScrollTopChange: (scrollTop: number) => void,
  plugins: readonly CompiledParquetPlugin[] = BUNDLED_PARQUET_PLUGINS,
): PluginRunResultView {
  const query = plugins.find(item => item.declaration.providerId === run.providerId)
    ?.contributions.query;
  if (!query) throw new Error("Run result has no compiled producing plugin");
  return query.renderResult({ run, sourceName, tabId, scrollTop, onScrollTopChange });
}

export function pluginRunEvidenceRows(
  run: PluginRunSnapshot,
  t: Translate,
  plugins: readonly CompiledParquetPlugin[] = BUNDLED_PARQUET_PLUGINS,
): readonly EvidenceRow[] {
  const query = plugins.find(item => item.declaration.providerId === run.providerId)
    ?.contributions.query;
  if (!query) throw new Error("Run evidence has no compiled producing plugin");
  return query.evidenceRows(run, t);
}

export function renderPluginRunOutlineDetail(
  run: PluginRunSnapshot,
  page: PluginRunRoute,
  selection: PlanInspectorProjection | null,
  plugins: readonly CompiledParquetPlugin[] = BUNDLED_PARQUET_PLUGINS,
): ReactNode {
  if (run.providerId !== page.providerId || !run.offeredRunPageKeys.includes(page.key)) {
    throw new Error("Run outline is outside its producing snapshot");
  }
  const query = plugins.find(item => item.declaration.providerId === run.providerId)
    ?.contributions.query;
  if (!query?.pages.some(item => item.key === page.key)) {
    throw new Error("Run outline has no compiled producing plugin");
  }
  return query.renderOutlineDetail?.(run, page, selection) ?? null;
}
