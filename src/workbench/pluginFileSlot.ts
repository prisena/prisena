import type { FileOverview, InspectionPageDetailState, InspectionPreviewState, PluginParquetFileRoute } from "../types";
import { BUNDLED_PLUGINS } from "../formats/frontend/plugins.generated";
import type { CompiledPlugin } from "../formats/frontend/pluginCapabilities";
import type { InspectionSessionTabState } from "./workspaceState";

type FileTab = Extract<InspectionSessionTabState, { kind: "file" }>;
export type PluginFileSlot = NonNullable<FileTab["pluginFileState"]>;

/** Only the Session's own producer admits a private File page, and only for its own target. */
export function pluginFileRouteIsAdmitted(
  overview: FileOverview,
  route: PluginParquetFileRoute,
  plugins: readonly CompiledPlugin[] = BUNDLED_PLUGINS,
): boolean {
  if (overview.worker?.workerGroupId !== route.providerId) return false;
  const plugin = plugins.find(
    ({ declaration }) => declaration.providerId === route.providerId
      && declaration.targetKind === overview.targetKind,
  );
  return plugin?.frontend.acceptPrivateFileRoute?.(route.key) === true;
}

/** Every complete plugin that declares File-Tab state owns it, whatever its capabilities. */
export function createPluginFileSlot(
  overview: FileOverview,
  plugins: readonly CompiledPlugin[] = BUNDLED_PLUGINS,
): PluginFileSlot | null {
  if (!overview.worker) return null;
  const plugin = plugins.find(
    ({ declaration }) => declaration.providerId === overview.worker?.workerGroupId
      && declaration.targetKind === overview.targetKind,
  );
  const contribution = plugin?.frontend.fileState;
  return contribution
    ? { providerId: plugin!.declaration.providerId, value: contribution.create() }
    : null;
}

function retainedFileState(tab: FileTab) {
  const slot = tab.pluginFileState;
  if (!slot) return null;
  const plugin = BUNDLED_PLUGINS.find(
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

/**
 * One `file-evidence/*` event into the producer's own File slot. Null when
 * the Tab's producer declares no such transition; the unchanged Tab when it
 * declines the event.
 */
export function transitionPluginFileEvidence(
  tab: FileTab,
  action: unknown,
  sessionClosing: boolean,
): FileTab | null {
  const retained = retainedFileState(tab);
  const transition = retained?.contribution?.transitionFileEvidence;
  if (!retained || !transition) return null;
  const next = transition(retained.slot.value, tab.route, action, sessionClosing);
  return next === undefined || next === retained.slot.value ? tab : {
    ...tab,
    pluginFileState: { ...retained.slot, value: next },
  };
}

export function discardPendingFileReadings(tab: FileTab): FileTab {
  const detail = readFilePageDetail(tab);
  const preview = readFilePreview(tab);
  const settled = withFilePreview(
    withFilePageDetail(tab, detail?.loading ? null : detail),
    preview?.loading ? null : preview,
  );
  // A producer's own in-flight File-Tab readings end with the Session too.
  const retained = retainedFileState(settled);
  const discard = retained?.contribution?.discardPending;
  if (!retained || !discard) return settled;
  const next = discard(retained.slot.value);
  return next === retained.slot.value ? settled : {
    ...settled,
    pluginFileState: { ...retained.slot, value: next },
  };
}
