import { createContext, useCallback, useContext, useLayoutEffect, type ReactNode } from "react";
import { createPortal } from "react-dom";
import type { WorkbenchViewId } from "../../workbenchLayout";

export type RunToolViewId = "runResults" | "planOperator";

export interface RunToolDockProjection {
  readonly activeTabId: string | null;
  readonly shown: ReadonlySet<WorkbenchViewId>;
  readonly targets: Readonly<Partial<Record<RunToolViewId, HTMLElement>>>;
  reveal(view: RunToolViewId): void;
  setPresence(view: RunToolViewId, tabId: string, present: boolean): void;
}

const RunToolDockContext = createContext<RunToolDockProjection | null>(null);

/** The Dock owns placement; a Run keeps the evidence and its presentation. */
export function RunToolDockScope({ value, children }: { value: RunToolDockProjection; children: ReactNode }) {
  return <RunToolDockContext.Provider value={value}>{children}</RunToolDockContext.Provider>;
}

export function useRunToolDock() { return useContext(RunToolDockContext); }

/** A mounted Run offers only the Tools its current presentation can supply. */
export function useRunToolPresence(view: RunToolViewId, tabId: string | undefined, enabled: boolean): void {
  const setPresence = useRunToolDock()?.setPresence;
  useLayoutEffect(() => {
    if (!setPresence || !tabId || !enabled) return;
    setPresence(view, tabId, true);
    return () => setPresence(view, tabId, false);
  }, [setPresence, view, tabId, enabled]);
}

/** Portals preserve the Run's React ownership and never copy its evidence. */
export function RunToolPortal({ view, tabId, children }: {
  view: RunToolViewId;
  tabId: string;
  children: ReactNode;
}) {
  const dock = useRunToolDock();
  const target = dock?.activeTabId === tabId ? dock.targets[view] : undefined;
  return target ? createPortal(children, target) : null;
}

/** The pure layout's frame provides a destination, including while collapsed. */
export function RunToolTarget({ view, attach }: {
  view: RunToolViewId;
  attach(view: RunToolViewId, target: HTMLDivElement | null): void;
}) {
  const ref = useCallback((target: HTMLDivElement | null) => attach(view, target), [attach, view]);
  return <div id={`run-tool-${view}`} className={`run-tool-target is-${view}`} ref={ref} />;
}
