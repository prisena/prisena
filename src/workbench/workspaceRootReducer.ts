import type { WorkspaceRoot } from "../types";
import {
  type InspectorWorkspaceState,
  type WorkspaceRootState,
} from "./workspaceState";

/**
 * Opening a folder replaces whichever Root is open, so the Explorer always
 * shows exactly one. Re-opening the current Root preserves its identity; the
 * Storage Browser owns its independently retained observation.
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
        },
    rootSelectionInFlight: false,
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
    const before = current.root.remote;
    const after = root.remote;
    if (current.root.kind === root.kind
      && current.root.displayName === root.displayName
      && current.root.displayPath === root.displayPath
      && before?.connectionRevision === after?.connectionRevision
      && before?.connectionName === after?.connectionName
      && before?.mountId === after?.mountId
      && before?.fileOpen.kind === after?.fileOpen.kind
      && before?.transport === after?.transport) return state;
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
