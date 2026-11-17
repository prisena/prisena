import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

/**
 * One request to open the Status Bar's Worker Availability panel, optionally
 * focused on a Worker row. Contextual unavailable actions and lost File Tabs
 * raise it so a single explanation/recovery surface serves every entry point
 * (ADR-0145); nothing here owns Worker state.
 */
export interface WorkerAvailabilityPanelRequest {
  readonly serial: number;
  readonly entryReference: string | null;
  readonly log?: WorkerLogTarget;
}

export interface WorkerLogTarget {
  readonly entryReference: string;
  readonly epochReference?: string;
  readonly jobId?: string;
}

export interface WorkerAvailabilityPanelController {
  readonly request: WorkerAvailabilityPanelRequest | null;
  open(entryReference?: string | null): void;
  openLog(entryReference: string, epochReference?: string, jobId?: string): void;
}

const NO_PANEL: WorkerAvailabilityPanelController = Object.freeze({
  request: null,
  open: () => {},
  openLog: () => {},
});

const WorkerAvailabilityPanelContext = createContext<WorkerAvailabilityPanelController>(NO_PANEL);

export function WorkerAvailabilityPanelProvider({ children }: { children: ReactNode }) {
  const [request, setRequest] = useState<WorkerAvailabilityPanelRequest | null>(null);
  const serial = useRef(0);
  const open = useCallback((entryReference?: string | null) => {
    serial.current += 1;
    setRequest({ serial: serial.current, entryReference: entryReference ?? null });
  }, []);
  const openLog = useCallback((entryReference: string, epochReference?: string, jobId?: string) => {
    serial.current += 1;
    setRequest({ serial: serial.current, entryReference, log: { entryReference, epochReference, jobId } });
  }, []);
  const value = useMemo(() => ({ request, open, openLog }), [open, openLog, request]);
  return (
    <WorkerAvailabilityPanelContext.Provider value={value}>
      {children}
    </WorkerAvailabilityPanelContext.Provider>
  );
}

export function useWorkerAvailabilityPanel(): WorkerAvailabilityPanelController {
  return useContext(WorkerAvailabilityPanelContext);
}
