import { FormatProviderScope } from "../../formats/frontend/context";
import {
  createContext,
  useContext,
  useMemo,
  type ReactNode,
} from "react";
import type {
  InspectorWorkspaceActions,
  PaneId,
  WorkspacePaneBinding,
} from "../../types";
import type { WorkbenchViewId } from "../../workbenchLayout";

export interface WorkbenchScrollMemory {
  read(key: string): number;
  write(key: string, value: number): void;
}

interface WorkbenchLayoutProjection {
  paneMap: ReadonlyMap<PaneId, WorkspacePaneBinding>;
  paneIds: readonly PaneId[];
  paneCount: number;
  activePaneId: PaneId;
  rootSelectionInFlight: boolean;
  runningSessionIds: readonly string[];
  scrollMemory: WorkbenchScrollMemory;
}

interface WorkbenchPaneProjection {
  pane: WorkspacePaneBinding;
  paneIndex: number;
  active: boolean;
  otherPaneId: PaneId | null;
  paneCount: number;
  rootSelectionInFlight: boolean;
  runningSessionIds: readonly string[];
  scrollMemory: WorkbenchScrollMemory;
}

const WorkbenchLayoutContext = createContext<WorkbenchLayoutProjection | null>(
  null,
);
const WorkbenchActionsContext = createContext<InspectorWorkspaceActions | null>(
  null,
);
const OpenReadersBusyContext = createContext(false);
export function useOpenReadersBusy() { return useContext(OpenReadersBusyContext); }

const WorkbenchPaneContext = createContext<WorkbenchPaneProjection | null>(null);

export function WorkbenchProjectionProvider({
  panes,
  activePaneId,
  rootSelectionInFlight,
  runningSessionIds,
  scrollMemory,
  actions,
  children,
}: {
  panes: readonly WorkspacePaneBinding[];
  activePaneId: PaneId;
  rootSelectionInFlight: boolean;
  runningSessionIds: readonly string[];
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
    rootSelectionInFlight,
    runningSessionIds,
    scrollMemory,
  }), [
    activePaneId,
    rootSelectionInFlight,
    paneIds,
    paneMap,
    panes.length,
    runningSessionIds,
    scrollMemory,
  ]);

  return (
    <WorkbenchActionsContext.Provider value={actions}>
      <WorkbenchLayoutContext.Provider value={layout}>
        <OpenReadersBusyContext.Provider value={panes.some(pane => pane.tabs.some(tab => tab.kind === "opening"
          && (tab.attempt?.snapshot?.status === "running" || tab.attempt?.snapshot?.status === "canceling")))}>
          {children}
        </OpenReadersBusyContext.Provider>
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
    rootSelectionInFlight: layout.rootSelectionInFlight,
    runningSessionIds: layout.runningSessionIds,
    scrollMemory: layout.scrollMemory,
  }) : null, [
    layout.activePaneId,
    layout.rootSelectionInFlight,
    layout.paneCount,
    layout.runningSessionIds,
    layout.scrollMemory,
    otherPaneId,
    pane,
    paneId,
    paneIndex,
  ]);

  if (!value) return null;
  return (
    <WorkbenchPaneContext.Provider value={value}>
      <FormatProviderScope provider={pane?.activeSession?.producer ?? pane?.activeSession?.document.overview.worker}>
        {children}
      </FormatProviderScope>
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

/**
 * How a surface inside the editor asks the Tool Dock to show one Tool View.
 *
 * The Dock's state and its one transition seam belong to the Workbench, and
 * the editor subtree holds neither: this is the one intent it may send, the
 * Dock's own `view.reveal`, which shows the View wherever the reader docked
 * it and never places it (ADR-0034). Absent outside a Workbench, where there
 * is no Dock to ask.
 */
const WorkbenchToolRevealContext = createContext<((view: WorkbenchViewId) => void) | null>(null);

export function WorkbenchToolRevealScope({
  reveal,
  children,
}: {
  reveal: (view: WorkbenchViewId) => void;
  children: ReactNode;
}) {
  return (
    <WorkbenchToolRevealContext.Provider value={reveal}>
      {children}
    </WorkbenchToolRevealContext.Provider>
  );
}

export function useWorkbenchToolReveal(): ((view: WorkbenchViewId) => void) | null {
  return useContext(WorkbenchToolRevealContext);
}
