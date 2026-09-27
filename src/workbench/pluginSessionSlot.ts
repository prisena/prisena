import type { ColumnChunkPage, FileOverview, InspectionRoute, ParquetLevels, ParquetPagePage, QuickLookState, RowGroup } from "../types";
import { BUNDLED_PLUGINS } from "../formats/frontend/plugins.generated";
import type { FormatStructureTransitionContext } from "../formats/frontend/types";
import type { CompiledPlugin } from "../formats/frontend/pluginCapabilities";
import type { InspectionSessionMetadataState, InspectionSessionState } from "./workspaceState";
import { sessionIsLive } from "./workspaceState";

export type PluginSessionSlot = NonNullable<InspectionSessionState["pluginSessionState"]>;
type StructureProjection = Readonly<Pick<
  InspectionSessionState,
  "metadata" | "pendingMetadata" | "pendingOutlineColumn" | "pendingOutlinePage"
>>;
const structureProjections = new WeakMap<InspectionSessionState, StructureProjection>();
const parquetProjections = new WeakMap<InspectionSessionMetadataState, Readonly<ParquetLevels>>();

/**
 * Give a complete plugin exactly the bounded Parquet levels it projects, not
 * the Session's subject key or Outline cache (Parquet page structure until the
 * Inspection Document replaces it).
 */
export function projectParquetLevels(metadata: InspectionSessionMetadataState): Readonly<ParquetLevels> {
  const cached = parquetProjections.get(metadata);
  if (cached) return cached;
  const projection = Object.freeze({
    rowGroups: metadata.rowGroups,
    rowGroupOffset: metadata.rowGroupOffset,
    rowGroupLimit: metadata.rowGroupLimit,
    rowGroupTotal: metadata.rowGroupTotal,
    columnPaths: metadata.columnPaths,
    columnChunks: metadata.columnChunks,
    pages: metadata.pages,
  });
  parquetProjections.set(metadata, projection);
  return projection;
}

/** Every complete plugin that declares Session state owns it, whatever its capabilities. */
export function createPluginSessionSlot(
  overview: FileOverview,
  plugins: readonly CompiledPlugin[] = BUNDLED_PLUGINS,
): PluginSessionSlot | null {
  if (!overview.worker) return null;
  const plugin = plugins.find(
    ({ declaration }) => declaration.providerId === overview.worker?.workerGroupId
      && declaration.targetKind === overview.targetKind,
  );
  const contribution = plugin?.frontend.sessionState;
  return contribution
    ? { providerId: plugin!.declaration.providerId, value: contribution.create(overview) }
    : null;
}

function retainedSessionState(session: InspectionSessionState) {
  const slot = session.pluginSessionState;
  if (!slot) return null;
  const plugin = BUNDLED_PLUGINS.find(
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

/** Project plugin-owned structure, or the shared fields of a Session without it. */
export function readSessionStructure(session: InspectionSessionState): StructureProjection {
  const cached = structureProjections.get(session);
  if (cached) return cached;
  const retained = retainedSessionState(session);
  const rowGroups = retained?.contribution?.readRowGroups?.(retained.slot.value);
  const columns = retained?.contribution?.readColumns?.(retained.slot.value);
  const pages = retained?.contribution?.readPages?.(retained.slot.value);
  const pending = retained?.contribution?.readStructuralPending?.(retained.slot.value);
  const projection: StructureProjection = {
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
    pendingMetadata: pending
      ? pending.pendingMetadata as InspectionSessionState["pendingMetadata"]
      : session.pendingMetadata,
    pendingOutlineColumn: pending
      ? pending.pendingOutlineColumn as InspectionSessionState["pendingOutlineColumn"]
      : session.pendingOutlineColumn,
    pendingOutlinePage: pending
      ? pending.pendingOutlinePage as InspectionSessionState["pendingOutlinePage"]
      : session.pendingOutlinePage,
  };
  structureProjections.set(session, projection);
  return projection;
}

export function transitionPluginStructure(
  session: InspectionSessionState,
  action: unknown,
  context: FormatStructureTransitionContext,
): { readonly session: InspectionSessionState; readonly error?: "clear" | { readonly message: string } } | null {
  const retained = retainedSessionState(session);
  const transition = retained?.contribution?.transitionStructure;
  if (!retained || !transition) return null;
  const outcome = transition(retained.slot.value, action, context);
  // A complete plugin owns its metadata namespace even when it declines one
  // action; only Sessions without this contribution use the shared reducer.
  if (outcome === undefined) return { session };
  retained.contribution?.readStructuralPending?.(outcome.value);
  return {
    session: outcome.value === retained.slot.value ? session : {
      ...session,
      pluginSessionState: { ...retained.slot, value: outcome.value },
    },
    ...(outcome.error === undefined ? {} : { error: outcome.error }),
  };
}

export function navigatePluginStructure(
  session: InspectionSessionState,
  route: InspectionRoute,
): InspectionSessionState {
  const retained = retainedSessionState(session);
  const navigate = retained?.contribution?.navigateStructure;
  if (!retained || !navigate) return session;
  const next = navigate(retained.slot.value, route);
  if (next === retained.slot.value) return session;
  retained.contribution?.readStructuralPending?.(next);
  return { ...session, pluginSessionState: { ...retained.slot, value: next } };
}


export function transitionPluginQuickLook(
  session: InspectionSessionState,
  action: unknown,
): InspectionSessionState | null {
  const retained = retainedSessionState(session);
  const transition = retained?.contribution?.transitionQuickLook;
  if (!retained || !transition) return null;
  const next = transition(retained.slot.value, action, !sessionIsLive(session));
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
