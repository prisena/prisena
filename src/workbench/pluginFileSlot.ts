import type { FileOverview, InspectionPageDetailState, InspectionPreviewState, PluginParquetFileRoute } from "../types";
import { BUNDLED_PARQUET_PLUGINS } from "../formats/frontend/plugins.generated";
import type { CompiledParquetPlugin } from "../formats/frontend/pluginCapabilities";
import type { InspectionSessionTabState } from "./workspaceState";

type FileTab = Extract<InspectionSessionTabState, { kind: "file" }>;
export type PluginFileSlot = NonNullable<FileTab["pluginFileState"]>;

const DEFAULT_PARQUET_PROVIDER_ID = BUNDLED_PARQUET_PLUGINS.find(
  (plugin) => plugin.declaration.pluginId === "parquet",
)?.declaration.providerId;

export function pluginFileRouteIsAdmitted(
  overview: FileOverview,
  route: PluginParquetFileRoute,
  plugins: readonly CompiledParquetPlugin[] = BUNDLED_PARQUET_PLUGINS,
): boolean {
  if (overview.targetKind !== "parquetFile"
    || overview.worker?.workerGroupId !== route.providerId) return false;
  const plugin = plugins.find(
    ({ declaration }) => declaration.providerId === route.providerId,
  );
  return plugin?.frontend.acceptPrivateFileRoute?.(route.key) === true;
}

/** The generated producer identity selects the only payload this adapter decodes. */
export function isDefaultParquetProducer(overview: FileOverview): boolean {
  return DEFAULT_PARQUET_PROVIDER_ID !== undefined
    && overview.targetKind === "parquetFile"
    && overview.worker?.workerGroupId === DEFAULT_PARQUET_PROVIDER_ID;
}

/** Every complete plugin that declares File-Tab state owns it, whatever its capabilities. */
export function createPluginFileSlot(
  overview: FileOverview,
  plugins: readonly CompiledParquetPlugin[] = BUNDLED_PARQUET_PLUGINS,
): PluginFileSlot | null {
  if (overview.targetKind !== "parquetFile" || !overview.worker) return null;
  const plugin = plugins.find(
    ({ declaration }) => declaration.providerId === overview.worker?.workerGroupId,
  );
  const contribution = plugin?.frontend.fileState;
  return contribution
    ? { providerId: plugin!.declaration.providerId, value: contribution.create() }
    : null;
}

function retainedFileState(tab: FileTab) {
  const slot = tab.pluginFileState;
  if (!slot) return null;
  const plugin = BUNDLED_PARQUET_PLUGINS.find(
    ({ declaration }) => declaration.providerId === slot.providerId,
  );
  if (!plugin) throw new Error("Retained File state has no compiled producer");
  return { slot, contribution: plugin.frontend.fileState };
}

export function readFileQuickLookUi(tab: FileTab): Readonly<{
  expanded: readonly string[];
  hoverKey: string | null;
  rowFilter: Readonly<Record<string, string>>;
}> {
  const retained = retainedFileState(tab);
  return retained?.contribution?.readQuickLookUi
    ? retained.contribution.readQuickLookUi(retained.slot.value)
    : { expanded: tab.quickLookExpanded, hoverKey: tab.quickLookHover,
        rowFilter: tab.quickLookRowFilter };
}

export function transitionPluginQuickLookUi(tab: FileTab, action: unknown): FileTab | null {
  const retained = retainedFileState(tab);
  const transition = retained?.contribution?.transitionQuickLookUi;
  if (!retained || !transition) return null;
  const next = transition(retained.slot.value, action);
  return next === retained.slot.value ? tab : {
    ...tab, pluginFileState: { ...retained.slot, value: next },
  };
}

export function readFilePageDetail(tab: FileTab): InspectionPageDetailState | null {
  const retained = retainedFileState(tab);
  return retained?.contribution?.readPageDetail
    ? retained.contribution.readPageDetail(retained.slot.value)
    : tab.pageDetail;
}

export function readFilePreview(tab: FileTab): InspectionPreviewState | null {
  const retained = retainedFileState(tab);
  return retained?.contribution?.readPreview
    ? retained.contribution.readPreview(retained.slot.value)
    : tab.preview;
}

export function withFilePreview(
  tab: FileTab,
  preview: InspectionPreviewState | null,
): FileTab {
  const retained = retainedFileState(tab);
  if (!retained?.contribution?.withPreview) {
    return tab.preview === preview ? tab : { ...tab, preview };
  }
  const next = retained.contribution.withPreview(retained.slot.value, preview);
  return next === retained.slot.value ? tab : {
    ...tab,
    pluginFileState: { ...retained.slot, value: next },
  };
}

export function withFilePageDetail(
  tab: FileTab,
  pageDetail: InspectionPageDetailState | null,
): FileTab {
  const retained = retainedFileState(tab);
  if (!retained?.contribution?.withPageDetail) {
    return tab.pageDetail === pageDetail ? tab : { ...tab, pageDetail };
  }
  const next = retained.contribution.withPageDetail(retained.slot.value, pageDetail);
  return next === retained.slot.value ? tab : {
    ...tab,
    pluginFileState: { ...retained.slot, value: next },
  };
}

export function transitionPluginPageDetail(
  tab: FileTab,
  action: unknown,
  sessionClosing: boolean,
): FileTab | null {
  const retained = retainedFileState(tab);
  const transition = retained?.contribution?.transitionPageDetail;
  if (!retained || !transition) return null;
  const next = transition(retained.slot.value, tab.route, action, sessionClosing);
  return next === retained.slot.value ? tab : {
    ...tab,
    pluginFileState: { ...retained.slot, value: next },
  };
}

export function transitionPluginPreview(
  tab: FileTab,
  action: unknown,
  busy: boolean,
): { readonly nextTab: FileTab | undefined } | null {
  const retained = retainedFileState(tab);
  const transition = retained?.contribution?.transitionPreview;
  if (!retained || !transition) return null;
  const next = transition(retained.slot.value, tab.route, action, busy);
  return { nextTab: next === undefined ? undefined : next === retained.slot.value
    ? tab : { ...tab, pluginFileState: { ...retained.slot, value: next } } };
}

export function discardPendingFileReadings(tab: FileTab): FileTab {
  const detail = readFilePageDetail(tab);
  const preview = readFilePreview(tab);
  return withFilePreview(
    withFilePageDetail(tab, detail?.loading ? null : detail),
    preview?.loading ? null : preview,
  );
}
