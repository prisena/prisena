import {
  createContext,
  useContext,
  useMemo,
  type ReactNode,
} from "react";
import type {
  InspectorWorkspaceActions,
  PaneId,
  WorkspaceOpenAttempt,
  WorkspacePaneBinding,
} from "../../types";

export interface WorkbenchScrollMemory {
  read(key: string): number;
  write(key: string, value: number): void;
}

interface WorkbenchLayoutProjection {
  paneMap: ReadonlyMap<PaneId, WorkspacePaneBinding>;
  paneIds: readonly PaneId[];
  paneCount: number;
  activePaneId: PaneId;
  opening: boolean;
  openAttempt: WorkspaceOpenAttempt | null;
  runningSessionId: string | null;
  scrollMemory: WorkbenchScrollMemory;
}

interface WorkbenchPaneProjection {
  pane: WorkspacePaneBinding;
  paneIndex: number;
  active: boolean;
  otherPaneId: PaneId | null;
  paneCount: number;
  opening: boolean;
  openAttempt: WorkspaceOpenAttempt | null;
  runningSessionId: string | null;
  scrollMemory: WorkbenchScrollMemory;
}

const WorkbenchLayoutContext = createContext<WorkbenchLayoutProjection | null>(
  null,
);
const WorkbenchActionsContext = createContext<InspectorWorkspaceActions | null>(
  null,
);
const WorkbenchPaneContext = createContext<WorkbenchPaneProjection | null>(null);

export function WorkbenchProjectionProvider({
  panes,
  activePaneId,
  opening,
  openAttempt,
  runningSessionId,
  scrollMemory,
  actions,
  children,
}: {
  panes: readonly WorkspacePaneBinding[];
  activePaneId: PaneId;
  opening: boolean;
  openAttempt: WorkspaceOpenAttempt | null;
  runningSessionId: string | null;
  scrollMemory: WorkbenchScrollMemory;
  actions: InspectorWorkspaceActions;
  children: ReactNode;
}) {
  const paneMap = useMemo(
    () => new Map(panes.map((pane) => [pane.id, pane])),
    [panes],
  );
  const paneIds = useMemo(() => panes.map((pane) => pane.id), [panes]);
  const layout = useMemo<WorkbenchLayoutProjection>(() => ({
    paneMap,
    paneIds,
    paneCount: panes.length,
    activePaneId,
    opening,
    openAttempt,
    runningSessionId,
    scrollMemory,
  }), [
    activePaneId,
    opening,
    openAttempt,
    paneIds,
    paneMap,
    panes.length,
    runningSessionId,
    scrollMemory,
  ]);

  return (
    <WorkbenchActionsContext.Provider value={actions}>
      <WorkbenchLayoutContext.Provider value={layout}>
        {children}
      </WorkbenchLayoutContext.Provider>
    </WorkbenchActionsContext.Provider>
  );
}

export function WorkbenchPaneProjectionProvider({
  paneId,
  children,
}: {
  paneId: PaneId;
  children: ReactNode;
}) {
  const layout = useWorkbenchLayout();
  const pane = layout.paneMap.get(paneId);
  const paneIndex = layout.paneIds.indexOf(paneId);
  const otherPaneId = layout.paneIds.find((candidate) => candidate !== paneId)
    ?? null;
  const value = useMemo<WorkbenchPaneProjection | null>(() => pane ? ({
    pane,
    paneIndex,
    active: layout.activePaneId === paneId,
    otherPaneId,
    paneCount: layout.paneCount,
    opening: layout.opening,
    openAttempt: layout.openAttempt,
    runningSessionId: layout.runningSessionId,
    scrollMemory: layout.scrollMemory,
  }) : null, [
    layout.activePaneId,
    layout.opening,
    layout.openAttempt,
    layout.paneCount,
    layout.runningSessionId,
    layout.scrollMemory,
    otherPaneId,
    pane,
    paneId,
    paneIndex,
  ]);

  if (!value) return null;
  return (
    <WorkbenchPaneContext.Provider value={value}>
      {children}
    </WorkbenchPaneContext.Provider>
  );
}

export function useWorkbenchLayout(): WorkbenchLayoutProjection {
  const value = useContext(WorkbenchLayoutContext);
  if (!value) {
    throw new Error("Workbench layout projection is unavailable");
  }
  return value;
}

export function useWorkbenchActions(): InspectorWorkspaceActions {
  const value = useContext(WorkbenchActionsContext);
  if (!value) {
    throw new Error("Workbench actions are unavailable");
  }
  return value;
}

export function useWorkbenchPane(): WorkbenchPaneProjection {
  const value = useContext(WorkbenchPaneContext);
  if (!value) {
    throw new Error("Workbench Pane projection is unavailable");
  }
  return value;
}
