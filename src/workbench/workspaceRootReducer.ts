import type { PaneId, WorkspaceEntry, WorkspaceRoot } from "../types";
import { findWorkspaceActivationSession } from "./workspaceSelectors";
import {
  createEmptyWorkspaceEntryCollection,
  workspaceCollectionKey,
  type InspectorWorkspaceState,
  type WorkspaceEntryCollectionState,
  type WorkspaceRootState,
} from "./workspaceState";
import type { InspectorWorkspaceAction } from "./workspaceActions";

const MAX_WORKSPACE_ENTRIES_PER_PARENT = 500;
const MAX_WORKSPACE_ENTRIES_PER_ROOT = 2_000;

export function addWorkspaceRoot(
  state: InspectorWorkspaceState,
  root: WorkspaceRoot,
): InspectorWorkspaceState {
  if (!root.rootId) return state;
  const current = state.workspaceRoots[root.rootId];
  if (current) {
    return {
      ...state,
      workspaceRoots: {
        ...state.workspaceRoots,
        [root.rootId]: { ...current, root: { ...root } },
      },
      opening: false,
      error: null,
      errorCategory: null,
    };
  }
  return {
    ...state,
    workspaceRoots: {
      ...state.workspaceRoots,
      [root.rootId]: {
        root: { ...root },
        removalRequestId: null,
        generation: null,
        collections: {},
      },
    },
    workspaceRootOrder: [...state.workspaceRootOrder, root.rootId],
    opening: false,
    error: null,
    errorCategory: null,
  };
}

export function startWorkspaceRootRemoval(
  state: InspectorWorkspaceState,
  rootId: string,
  requestId: string,
): InspectorWorkspaceState {
  const root = state.workspaceRoots[rootId];
  if (!root || root.removalRequestId !== null) return state;
  return updateWorkspaceRoot(state, rootId, {
    ...root,
    removalRequestId: requestId,
    collections: Object.fromEntries(
      Object.entries(root.collections).map(([key, collection]) => [
        key,
        {
          ...collection,
          status: collection.status === "loading"
            ? (collection.items.length > 0 ? "loaded" : "idle")
            : collection.status,
          requestId: null,
          requestedCursor: null,
        },
      ]),
    ),
  });
}

export function finishWorkspaceRootRemoval(
  state: InspectorWorkspaceState,
  rootId: string,
  requestId: string,
): InspectorWorkspaceState {
  if (state.workspaceRoots[rootId]?.removalRequestId !== requestId) return state;
  const workspaceRoots = { ...state.workspaceRoots };
  delete workspaceRoots[rootId];
  return {
    ...state,
    workspaceRoots,
    workspaceRootOrder: state.workspaceRootOrder.filter((id) => id !== rootId),
  };
}

export function failWorkspaceRootRemoval(
  state: InspectorWorkspaceState,
  rootId: string,
  requestId: string,
  error: string,
): InspectorWorkspaceState {
  const root = state.workspaceRoots[rootId];
  if (root?.removalRequestId !== requestId) return state;
  return {
    ...updateWorkspaceRoot(state, rootId, {
      ...root,
      removalRequestId: null,
    }),
    error,
    errorCategory: "workspaceDiscovery",
  };
}

export function startWorkspaceEntryLoad(
  state: InspectorWorkspaceState,
  action: Extract<
    InspectorWorkspaceAction,
    { type: "workspace-entry/load-started" }
  >,
): InspectorWorkspaceState {
  const root = state.workspaceRoots[action.rootId];
  if (!root || root.removalRequestId !== null) return state;
  const key = workspaceCollectionKey(action.parentEntryId);
  const previous = root.collections[key]
    ?? createEmptyWorkspaceEntryCollection();
  if (action.cursor !== undefined && previous.nextCursor !== action.cursor) {
    return state;
  }
  const refreshesRoot = action.parentEntryId === undefined
    && action.cursor === undefined;
  const loadingCollection = refreshesRoot
    ? createEmptyWorkspaceEntryCollection()
    : previous;
  return updateWorkspaceRoot(state, action.rootId, {
    ...root,
    generation: refreshesRoot ? null : root.generation,
    collections: {
      ...(refreshesRoot ? {} : root.collections),
      [key]: {
        ...loadingCollection,
        status: "loading",
        error: null,
        requestId: action.requestId,
        requestedCursor: action.cursor ?? null,
      },
    },
  });
}

export function finishWorkspaceEntryLoad(
  state: InspectorWorkspaceState,
  action: Extract<
    InspectorWorkspaceAction,
    { type: "workspace-entry/load-succeeded" }
  >,
): InspectorWorkspaceState {
  const root = state.workspaceRoots[action.rootId];
  if (
    !root
    || root.removalRequestId !== null
    || action.page.rootId !== action.rootId
    || action.page.parentEntryId !== action.parentEntryId
  ) return state;
  const key = workspaceCollectionKey(action.parentEntryId);
  const previous = root.collections[key];
  if (
    !previous
    || previous.requestId !== action.requestId
    || previous.requestedCursor !== (action.cursor ?? null)
  ) return state;

  const generationChanged = root.generation !== null
    && root.generation !== action.page.generation;
  if (generationChanged && action.parentEntryId !== undefined) {
    return updateWorkspaceRoot(state, action.rootId, {
      ...root,
      generation: action.page.generation,
      collections: {},
    });
  }
  if (generationChanged && action.cursor !== undefined) {
    return updateWorkspaceRoot(state, action.rootId, {
      ...root,
      generation: action.page.generation,
      collections: {},
    });
  }

  const replacesRootTree = action.parentEntryId === undefined
    && action.cursor === undefined;
  let collections = replacesRootTree ? {} : { ...root.collections };
  if (!replacesRootTree && action.cursor === undefined) {
    collections = removeLoadedDescendants(collections, previous.items);
  }

  const existingItems = action.cursor === undefined ? [] : previous.items;
  const uniqueItems = appendUniqueWorkspaceEntries(existingItems, action.page.items);
  const entriesOutsideCollection = Object.entries(collections).reduce(
    (count, [collectionKey, collection]) => (
      collectionKey === key ? count : count + collection.items.length
    ),
    0,
  );
  const availableForRoot = Math.max(
    0,
    MAX_WORKSPACE_ENTRIES_PER_ROOT - entriesOutsideCollection,
  );
  const retainedItems = uniqueItems.slice(
    0,
    Math.min(MAX_WORKSPACE_ENTRIES_PER_PARENT, availableForRoot),
  );
  const reachedFrontendBound = retainedItems.length < uniqueItems.length;
  collections[key] = {
    status: "loaded",
    items: retainedItems,
    nextCursor: reachedFrontendBound ? null : action.page.nextCursor ?? null,
    truncated: action.page.truncated || reachedFrontendBound,
    error: null,
    requestId: null,
    requestedCursor: null,
    generation: action.page.generation,
  };
  return updateWorkspaceRoot(state, action.rootId, {
    ...root,
    generation: action.page.generation,
    collections,
  });
}

export function failWorkspaceEntryLoad(
  state: InspectorWorkspaceState,
  action: Extract<
    InspectorWorkspaceAction,
    { type: "workspace-entry/load-failed" }
  >,
): InspectorWorkspaceState {
  const root = state.workspaceRoots[action.rootId];
  if (!root || root.removalRequestId !== null) return state;
  const key = workspaceCollectionKey(action.parentEntryId);
  const collection = root.collections[key];
  if (!collection || collection.requestId !== action.requestId) return state;
  return updateWorkspaceRoot(state, action.rootId, {
    ...root,
    collections: {
      ...root.collections,
      [key]: {
        ...collection,
        status: "error",
        error: action.error,
        requestId: null,
        requestedCursor: null,
      },
    },
  });
}

export function focusExistingWorkspaceSession(
  state: InspectorWorkspaceState,
  sessionIds: readonly string[],
  sourceRevision: string,
  preferredPaneId: PaneId,
): InspectorWorkspaceState {
  const target = findWorkspaceActivationSession(
    state,
    sessionIds,
    sourceRevision,
    preferredPaneId,
  );
  if (!target) return state;
  const pane = state.panes[target.paneId];
  return {
    ...state,
    activePaneId: target.paneId,
    panes: {
      ...state.panes,
      [target.paneId]: { ...pane, activeTabId: target.tabId },
    },
  };
}

function updateWorkspaceRoot(
  state: InspectorWorkspaceState,
  rootId: string,
  root: WorkspaceRootState,
): InspectorWorkspaceState {
  return {
    ...state,
    workspaceRoots: { ...state.workspaceRoots, [rootId]: root },
  };
}

function appendUniqueWorkspaceEntries(
  existing: readonly WorkspaceEntry[],
  incoming: readonly WorkspaceEntry[],
): WorkspaceEntry[] {
  const seen = new Set<string>();
  const result: WorkspaceEntry[] = [];
  for (const entry of [...existing, ...incoming]) {
    if (seen.has(entry.entryId)) continue;
    seen.add(entry.entryId);
    result.push({ ...entry });
  }
  return result;
}

function removeLoadedDescendants(
  collections: Record<string, WorkspaceEntryCollectionState>,
  entries: readonly WorkspaceEntry[],
): Record<string, WorkspaceEntryCollectionState> {
  const next = { ...collections };
  const pending = entries
    .filter((entry) => entry.kind === "directory")
    .map((entry) => entry.entryId);
  const visited = new Set<string>();
  while (pending.length > 0) {
    const entryId = pending.pop();
    if (!entryId || visited.has(entryId)) continue;
    visited.add(entryId);
    const key = workspaceCollectionKey(entryId);
    const collection = next[key];
    if (collection) {
      pending.push(...collection.items
        .filter((entry) => entry.kind === "directory")
        .map((entry) => entry.entryId));
      delete next[key];
    }
  }
  return next;
}
