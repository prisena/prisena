import type {
  PaneId,
  WorkspaceEntry,
  WorkspaceEntryRecognitionBatch,
  WorkspaceRoot,
} from "../types";
import { findWorkspaceActivationSession } from "./workspaceSelectors";
import {
  createEmptyWorkspaceEntryCollection,
  workspaceCollectionKey,
  type InspectorWorkspaceState,
  type WorkspaceEntryCollectionState,
  type WorkspaceRootState,
} from "./workspaceState";
import type { InspectorWorkspaceAction } from "./workspaceActions";

/**
 * Opening a folder replaces whichever Root is open, so the Explorer always
 * shows exactly one. Re-opening the Root already there keeps its loaded tree
 * rather than discarding a listing the user can still see.
 */
export function addWorkspaceRoot(
  state: InspectorWorkspaceState,
  root: WorkspaceRoot,
): InspectorWorkspaceState {
  if (!root.rootId) return state;
  const current = state.workspaceRoot;
  const retained = current?.root.rootId === root.rootId;
  return {
    ...state,
    workspaceRoot: retained
      ? { ...current, root: { ...root } }
      : {
          root: { ...root },
          removalRequestId: null,
          generation: null,
          collections: {},
        },
    opening: false,
    openAttempt: null,
    error: null,
    errorCategory: null,
  };
}

/**
 * Reconciles the renderer projection with the invoking native Window's
 * authoritative Root binding. An application-wide Connection change can
 * invalidate a mounted Root without closing this Window's retained Tabs or
 * Sessions, and late listing completions must immediately lose their owner.
 */
export function synchronizeNativeWorkspaceRoot(
  state: InspectorWorkspaceState,
  root: WorkspaceRoot | null,
): InspectorWorkspaceState {
  const current = state.workspaceRoot;
  if (root === null) {
    return current === null ? state : { ...state, workspaceRoot: null };
  }
  if (current?.root.rootId === root.rootId) {
    if (current.root.kind === root.kind
      && current.root.displayName === root.displayName
      && current.root.displayPath === root.displayPath) return state;
    return {
      ...state,
      workspaceRoot: { ...current, root: { ...root } },
    };
  }
  return {
    ...state,
    workspaceRoot: {
      root: { ...root },
      removalRequestId: null,
      generation: null,
      collections: {},
    },
  };
}

export function startWorkspaceRootRemoval(
  state: InspectorWorkspaceState,
  rootId: string,
  requestId: string,
): InspectorWorkspaceState {
  const root = rootMatching(state, rootId);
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
  if (rootMatching(state, rootId)?.removalRequestId !== requestId) return state;
  return { ...state, workspaceRoot: null };
}

export function failWorkspaceRootRemoval(
  state: InspectorWorkspaceState,
  rootId: string,
  requestId: string,
  error: string,
): InspectorWorkspaceState {
  const root = rootMatching(state, rootId);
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
  const root = rootMatching(state, action.rootId);
  if (!root || root.removalRequestId !== null) return state;
  const key = workspaceCollectionKey(action.parentEntryId);
  const previous = root.collections[key]
    ?? createEmptyWorkspaceEntryCollection();
  if (previous.status === "loading") return state;
  if (action.cursor !== undefined && previous.nextCursor !== action.cursor) {
    return state;
  }
  // A refresh keeps the tree it is about to replace on screen: the swap is
  // atomic on completion, so a slow or failing refresh never costs the user
  // the listing they can still read. Nulling the Generation disables the
  // mismatch check while the refresh is in flight.
  const refreshesRoot = action.parentEntryId === undefined
    && action.cursor === undefined;
  return updateWorkspaceRoot(state, action.rootId, {
    ...root,
    generation: refreshesRoot ? null : root.generation,
    collections: {
      ...root.collections,
      [key]: {
        ...previous,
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
  const root = rootMatching(state, action.rootId);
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
  // A cursor-less child page is an authoritative listing only when it carries
  // no further Cursor. A partial first page re-aligns an already loaded
  // Collection instead of restarting it, so re-visiting a directory never
  // pushes entries the user can already see behind a Load more row.
  const replacesItems = replacesRootTree
    || (action.cursor === undefined && action.page.nextCursor === undefined);
  const retainedItems = appendUniqueWorkspaceEntries(
    replacesItems ? [] : previous.items,
    carryRecognitionForward(action.page.items, previous.items),
  );

  let collections = replacesRootTree ? {} : { ...root.collections };
  if (!replacesRootTree && action.cursor === undefined) {
    // Only entries this listing dropped lose their loaded sub-trees; a
    // directory that survived keeps the children already expanded under it.
    const retained = new Set(retainedItems.map((entry) => entry.entryId));
    collections = removeLoadedDescendants(
      collections,
      previous.items.filter((entry) => !retained.has(entry.entryId)),
    );
  }
  collections[key] = {
    status: "loaded",
    items: retainedItems,
    nextCursor: action.page.nextCursor ?? null,
    truncated: action.page.truncated,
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

export function applyWorkspaceEntryRecognition(
  state: InspectorWorkspaceState,
  batch: WorkspaceEntryRecognitionBatch,
): InspectorWorkspaceState {
  const root = rootMatching(state, batch.rootId);
  if (!root || root.generation !== batch.generation || root.removalRequestId !== null) {
    return state;
  }
  const updates = new Map(batch.items.map((entry) => [entry.entryId, entry]));
  let changed = false;
  const collections = Object.fromEntries(
    Object.entries(root.collections).map(([key, collection]) => {
      let collectionChanged = false;
      const items = collection.items.map((entry) => {
        const update = updates.get(entry.entryId);
        if (!update || update.parentEntryId !== entry.parentEntryId) return entry;
        changed = true;
        collectionChanged = true;
        return { ...update };
      });
      return [key, collectionChanged ? { ...collection, items } : collection];
    }),
  );
  return changed
    ? updateWorkspaceRoot(state, batch.rootId, { ...root, collections })
    : state;
}

export function failWorkspaceEntryLoad(
  state: InspectorWorkspaceState,
  action: Extract<
    InspectorWorkspaceAction,
    { type: "workspace-entry/load-failed" }
  >,
): InspectorWorkspaceState {
  const root = rootMatching(state, action.rootId);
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

/** The open Root, but only when it is the one the action names. */
function rootMatching(
  state: InspectorWorkspaceState,
  rootId: string,
): WorkspaceRootState | null {
  const root = state.workspaceRoot;
  return root && root.root.rootId === rootId ? root : null;
}

function updateWorkspaceRoot(
  state: InspectorWorkspaceState,
  rootId: string,
  root: WorkspaceRootState,
): InspectorWorkspaceState {
  if (state.workspaceRoot?.root.rootId !== rootId) return state;
  return { ...state, workspaceRoot: root };
}

/**
 * Recognition is a round trip of its own, so a re-listed Entry arrives
 * unrecognized even where nothing about it changed. Holding the previous
 * answer for the same path and structural kind keeps a row's affordance
 * steady across a refresh, instead of making the whole tree inert for as long
 * as recognition takes; the real answer replaces it the moment it lands, and
 * activation is authorized natively either way.
 */
function carryRecognitionForward(
  incoming: readonly WorkspaceEntry[],
  previous: readonly WorkspaceEntry[],
): readonly WorkspaceEntry[] {
  if (previous.length === 0) return incoming;
  const recognized = new Map(
    previous
      .filter((entry) => entry.recognition.status !== "checking")
      .map((entry) => [entry.relativeDisplayPath, entry]),
  );
  if (recognized.size === 0) return incoming;
  return incoming.map((entry) => {
    if (entry.recognition.status !== "checking") return entry;
    const previousEntry = recognized.get(entry.relativeDisplayPath);
    return previousEntry?.structuralKind === entry.structuralKind
      ? { ...entry, recognition: previousEntry.recognition }
      : entry;
  });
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

/** Drops the Collections reachable only through entries that disappeared. */
function removeLoadedDescendants(
  collections: Record<string, WorkspaceEntryCollectionState>,
  departed: readonly WorkspaceEntry[],
): Record<string, WorkspaceEntryCollectionState> {
  const next = { ...collections };
  const pending = departed
    .filter((entry) => entry.structuralKind === "directory")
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
        .filter((entry) => entry.structuralKind === "directory")
        .map((entry) => entry.entryId));
      delete next[key];
    }
  }
  return next;
}
