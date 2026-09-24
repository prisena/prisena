import type { FileOverview, InspectionPageDetailState, InspectionPreviewState } from "../types";
import { BUNDLED_PARQUET_PLUGINS } from "../formats/frontend/plugins.generated";
import type { InspectionSessionTabState } from "./workspaceState";

type FileTab = Extract<InspectionSessionTabState, { kind: "file" }>;
export type PluginFileSlot = NonNullable<FileTab["pluginFileState"]>;

const DEFAULT_PARQUET_PROVIDER_ID = BUNDLED_PARQUET_PLUGINS.find(
  (plugin) => plugin.declaration.pluginId === "parquet",
)?.declaration.providerId;

/** The generated producer identity selects the only payload this adapter decodes. */
export function isDefaultParquetProducer(overview: FileOverview): boolean {
  return DEFAULT_PARQUET_PROVIDER_ID !== undefined
    && overview.targetKind === "parquetFile"
    && overview.worker?.workerGroupId === DEFAULT_PARQUET_PROVIDER_ID;
}

export function createPluginFileSlot(overview: FileOverview): PluginFileSlot | null {
  if (overview.targetKind !== "parquetFile" || !overview.worker) return null;
  const plugin = BUNDLED_PARQUET_PLUGINS.find(
    ({ declaration }) => declaration.providerId === overview.worker?.workerGroupId,
  );
  const contribution = plugin?.declaration.capabilities.includes("metadataPreview")
    ? plugin.frontend.fileState : undefined;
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

export function readFilePageDetail(tab: FileTab): InspectionPageDetailState | null {
  const retained = retainedFileState(tab);
  return retained?.contribution?.readPageDetail
    ? retained.contribution.readPageDetail(retained.slot.value)
    : tab.pageDetail;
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
): { readonly next: InspectionPreviewState | null | undefined } | null {
  const transition = retainedFileState(tab)?.contribution?.transitionPreview;
  return transition
    ? { next: transition(tab.preview, tab.route, action, busy) }
    : null;
}
