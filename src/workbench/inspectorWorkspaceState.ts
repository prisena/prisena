/**
 * Compatibility barrel for the former monolithic Workspace state module.
 * New code should import the focused state, reducer, selector, route, layout,
 * or preview-scope module directly.
 */
export {
  createInspectorWorkspaceState,
  emptyMetadata,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "./workspaceReducer";
export {
  inspectionRouteKey,
  normalizeInspectionRoute,
  routeForLatestRevision,
} from "./inspectionRoute";
export {
  getLeafPaneIds,
  removePaneNode,
  setSplitRatio,
  splitPaneNode,
} from "./layoutTree";
export {
  parquetPageCollectionKey,
  inspectionPreviewScopeKey,
  inspectionPreviewScopeKeyForRoute,
} from "./previewScope";
export {
  findSessionPaneId,
  findTabPaneId,
  findWorkspaceActivationSession,
  getActiveSessionState,
  getPaneState,
  getSessionState,
  getTabState,
  getWorkspaceRootState,
  projectInspectionSessionReference,
  projectInspectionTab,
  projectPaneState,
  projectSessionState,
  projectWorkspacePaneBindings,
  projectWorkspacePanes,
  projectWorkspaceRootBinding,
  resolveWorkspaceEntryPlacement,
  sessionTabReferenceCount,
  workspaceBusy,
  type ProjectedInspectionSession,
  type ProjectedWorkspacePane,
} from "./workspaceSelectors";
export type {
  InspectionSessionBusy,
  InspectionSessionMetadataState,
  InspectionSessionSeed,
  InspectionSessionState,
  InspectionTabState,
  InspectorPaneState,
  InspectorWorkspaceState,
  ScrollPosition,
  SessionOpenPlacement,
  WorkspaceEntryCollectionState,
  WorkspaceRootState,
} from "./workspaceState";
