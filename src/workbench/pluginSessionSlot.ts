import type { BoundedPage, ColumnChunkPage, FileOverview, ParquetPagePage, QuickLookState, RowGroup } from "../types";
import { BUNDLED_PARQUET_PLUGINS } from "../formats/frontend/plugins.generated";
import type { InspectionSessionState } from "./workspaceState";

export type PluginSessionSlot = NonNullable<InspectionSessionState["pluginSessionState"]>;

export function createPluginSessionSlot(overview: FileOverview): PluginSessionSlot | null {
  if (overview.targetKind !== "parquetFile" || !overview.worker) return null;
  const plugin = BUNDLED_PARQUET_PLUGINS.find(
    ({ declaration }) => declaration.providerId === overview.worker?.workerGroupId,
  );
  const contribution = plugin?.declaration.capabilities.includes("metadataPreview")
    ? plugin.frontend.sessionState : undefined;
  return contribution
    ? { providerId: plugin!.declaration.providerId, value: contribution.create(overview) }
    : null;
}

function retainedSessionState(session: InspectionSessionState) {
  const slot = session.pluginSessionState;
  if (!slot) return null;
  const plugin = BUNDLED_PARQUET_PLUGINS.find(
    ({ declaration }) => declaration.providerId === slot.providerId,
  );
  if (!plugin) throw new Error("Retained Session state has no compiled producer");
  return { slot, contribution: plugin.frontend.sessionState };
}

export function readSessionQuickLook(
  session: InspectionSessionState,
): Readonly<Record<string, QuickLookState>> {
  const retained = retainedSessionState(session);
  return retained?.contribution?.readQuickLook
    ? retained.contribution.readQuickLook(retained.slot.value)
    : session.quickLook;
}

/** One owner read seam for the structural fields still held by the legacy adapter. */
export function readSessionStructure(session: InspectionSessionState): Readonly<Pick<
  InspectionSessionState,
  "metadata" | "pendingMetadata" | "pendingOutlineColumn" | "pendingOutlinePage"
>> {
  const retained = retainedSessionState(session);
  const rowGroups = retained?.contribution?.readRowGroups?.(retained.slot.value);
  const columns = retained?.contribution?.readColumns?.(retained.slot.value);
  const pages = retained?.contribution?.readPages?.(retained.slot.value);
  return {
    metadata: rowGroups || columns || pages ? {
      ...session.metadata,
      ...(rowGroups ? {
        rowGroups: rowGroups.items as RowGroup[],
        rowGroupOffset: rowGroups.offset,
        rowGroupLimit: rowGroups.limit,
        rowGroupTotal: rowGroups.total,
      } : {}),
      ...(columns ? {
        columnPaths: columns.columnPaths as Record<number, string>,
        columnChunks: columns.columnChunks as Record<number, ColumnChunkPage>,
      } : {}),
      ...(pages ? {
        pages: pages.pages as Record<string, ParquetPagePage>,
        outlinePages: pages.outlinePages as Record<string, ParquetPagePage>,
      } : {}),
    } : session.metadata,
    pendingMetadata: session.pendingMetadata,
    pendingOutlineColumn: session.pendingOutlineColumn,
    pendingOutlinePage: session.pendingOutlinePage,
  };
}

type PagesTransition =
  | { readonly kind: "rowGroupsLoaded" | "columnsLoaded" }
  | { readonly kind: "routeLoaded" | "outlineLoaded"; readonly page: ParquetPagePage };

/** Null means the table/development adapter keeps its shared Page windows. */
export function transitionPluginPages(
  session: InspectionSessionState,
  event: PagesTransition,
): InspectionSessionState | null {
  const retained = retainedSessionState(session);
  const transition = retained?.contribution?.transitionPages;
  if (!retained || !transition) return null;
  const next = transition(retained.slot.value, event);
  return next === retained.slot.value ? session : {
    ...session,
    pluginSessionState: { ...retained.slot, value: next },
  };
}

type ColumnTransition =
  | { readonly kind: "rowGroupsLoaded"; readonly sameSubject: boolean }
  | { readonly kind: "routeLoaded"; readonly rowGroup: number; readonly page: ColumnChunkPage }
  | { readonly kind: "outlineLoaded"; readonly page: ColumnChunkPage };

/** Null means the table/development adapter keeps its shared columns. */
export function transitionPluginColumns(
  session: InspectionSessionState,
  event: ColumnTransition,
): InspectionSessionState | null {
  const retained = retainedSessionState(session);
  const transition = retained?.contribution?.transitionColumns;
  if (!retained || !transition) return null;
  const next = transition(retained.slot.value, event);
  return next === retained.slot.value ? session : {
    ...session,
    pluginSessionState: { ...retained.slot, value: next },
  };
}

/** Null means the table/development adapter remains the sole writer. */
export function retainPluginRowGroups(
  session: InspectionSessionState,
  page: BoundedPage<RowGroup>,
): InspectionSessionState | null {
  const retained = retainedSessionState(session);
  const retain = retained?.contribution?.withRowGroups;
  if (!retained || !retain) return null;
  const next = retain(retained.slot.value, page);
  return next === retained.slot.value ? session : {
    ...session,
    pluginSessionState: { ...retained.slot, value: next },
  };
}

export function transitionPluginQuickLook(
  session: InspectionSessionState,
  action: unknown,
): InspectionSessionState | null {
  const retained = retainedSessionState(session);
  const transition = retained?.contribution?.transitionQuickLook;
  if (!retained || !transition) return null;
  const next = transition(retained.slot.value, action, session.closeRequest !== null);
  return next === retained.slot.value ? session : {
    ...session,
    pluginSessionState: { ...retained.slot, value: next },
  };
}

export function discardPendingPluginSession(
  session: InspectionSessionState,
): InspectionSessionState {
  const retained = retainedSessionState(session);
  const discard = retained?.contribution?.discardPending;
  if (!retained || !discard) return session;
  const next = discard(retained.slot.value);
  return next === retained.slot.value ? session : {
    ...session,
    pluginSessionState: { ...retained.slot, value: next },
  };
}
