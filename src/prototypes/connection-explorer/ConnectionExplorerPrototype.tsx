// Three variants of Connection management, switchable via ?variant=. Variant B
// also tests application-scoped Connections against zero-or-one Root per
// simulated Window. THROWAWAY PROTOTYPE ONLY: all state and latency are
// in-memory; no Tauri, Keychain, S3, settings, native Window, or IPC.

import {
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type FormEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
  type RefObject,
  type SetStateAction,
} from "react";

import { PrototypeSwitcher, type PrototypeVariant } from "../PrototypeSwitcher";
import { VariantA } from "./VariantA";
import { VariantB } from "./VariantB";
import { VariantC } from "./VariantC";
import type {
  ConnectionId,
  CredentialAvailability,
  CredentialSource,
  DiscoveryOutcome,
  PrototypeActions,
  PrototypeConnection,
  PrototypeMountDraft,
  PrototypeRoot,
  PrototypeState,
  RootId,
  VariantProps,
} from "./prototypeTypes";

type VariantKey = "A" | "B" | "C";
type Appearance = "dark" | "light";

interface ConnectionDraft {
  name: string;
  endpoint: string;
  region: string;
  transport: "https" | "http";
  source: CredentialSource;
  profileName?: string;
}

type ActiveEditor = "target" | "connections";
type ActivityView = "explorer" | "connections";

type ConnectionsEditorRoute =
  | { kind: "detail"; connectionId: ConnectionId | null }
  | {
      kind: "form";
      mode: "create" | "edit";
      connectionId: ConnectionId | null;
      draft: ConnectionDraft;
    }
  | {
      kind: "credentialHandoff";
      connectionId: ConnectionId | null;
      ownerWindowId: string;
      taskId: string;
    }
  | { kind: "mount"; connectionId: ConnectionId; draft: PrototypeMountDraft }
  | { kind: "delete"; connectionId: ConnectionId };

interface ConnectionsEditorState {
  open: boolean;
  route: ConnectionsEditorRoute;
}

interface PrototypeWindowState {
  id: string;
  label: string;
  rootId: RootId | null;
  activeActivity: ActivityView;
  selectedConnectionId: ConnectionId;
  activeTargetId: string | null;
  openTargetIds: string[];
  activeEditor: ActiveEditor;
  connectionsEditor: ConnectionsEditorState;
  discovery: PrototypeState["discovery"];
  editingConnectionId: ConnectionId | null;
  pendingDraft: ConnectionDraft | null;
  returnFocusId: string | null;
}

const variants: PrototypeVariant<VariantKey>[] = [
  {
    key: "A",
    name: "Tree-first inline",
    stance: "Connections, Roots, and Targets remain visibly nested",
  },
  {
    key: "B",
    name: "Connections Activity",
    stance: "Application Connections; one path and independent Tabs per Window",
  },
  {
    key: "C",
    name: "Task-first mount",
    stance: "Permanent tree stays lean; Connect opens a guided task surface",
  },
];

const initialConnections: PrototypeConnection[] = [
  {
    id: "connection-prod",
    revision: "cr_018",
    name: "Analytics production",
    endpoint: "https://s3.us-east-1.amazonaws.com",
    region: "us-east-1",
    transport: "https",
    source: "environmentOnly",
    availability: "ready",
    endpointState: "reachable",
    checkState: "idle",
    previousRevisionCount: 0,
  },
  {
    id: "connection-silo",
    revision: "cr_006",
    name: "Local Silo lab",
    endpoint: "http://127.0.0.1:9000",
    region: "us-east-1",
    transport: "http",
    source: "keychainStatic",
    availability: "locked",
    endpointState: "unchecked",
    checkState: "idle",
    previousRevisionCount: 2,
  },
  {
    id: "connection-public",
    revision: "cr_003",
    name: "Public samples",
    endpoint: "https://objects.example.test",
    region: "auto",
    transport: "https",
    source: "anonymous",
    availability: "ready",
    endpointState: "unavailable",
    checkState: "idle",
    previousRevisionCount: 0,
  },
];

const initialRoots: PrototypeRoot[] = [
  {
    id: "root-warehouse",
    connectionId: "connection-prod",
    bucket: "analytics-prod",
    prefix: "warehouse",
    region: "us-east-1",
    status: "ready",
    targets: [
      { id: "target-orders", name: "orders", kind: "paimon", open: true },
      { id: "target-trips", name: "yellow_tripdata.parquet", kind: "parquet", open: false },
      { id: "target-archive", name: "archive", kind: "folder", open: false },
    ],
  },
  {
    id: "root-events",
    connectionId: "connection-prod",
    bucket: "analytics-prod",
    prefix: "raw/events",
    region: "us-east-1",
    status: "error",
    error: "The last bounded listing timed out. Cached entries were preserved.",
    targets: [
      { id: "target-events", name: "events-2026-08.parquet", kind: "parquet", open: false },
    ],
  },
  {
    id: "root-silo",
    connectionId: "connection-silo",
    bucket: "demo",
    prefix: "tables",
    region: "us-east-1",
    status: "credentialUnavailable",
    error: "Credential Binding is locked. Unlock macOS, then Retry.",
    targets: [],
  },
];

const initialState: PrototypeState = {
  connections: initialConnections,
  roots: initialRoots,
  selectedConnectionId: "connection-silo",
  selectedRootId: "root-warehouse",
  activeTargetId: "target-orders",
  openTargetIds: ["target-orders"],
  discovery: {
    requestId: null,
    connectionId: null,
    revision: null,
    outcome: "idle",
    page: 0,
    hasNextPage: false,
  },
  overlay: "none",
  announcement: "Prototype ready. No native or remote operation was performed.",
  lastEvent: "Opened throwaway prototype with Local Silo lab selected.",
};

const initialWindows: PrototypeWindowState[] = [
  {
    id: "window-warehouse",
    label: "Window 1",
    rootId: "root-warehouse",
    activeActivity: "explorer",
    selectedConnectionId: "connection-prod",
    activeTargetId: "target-orders",
    openTargetIds: ["target-orders"],
    activeEditor: "target",
    connectionsEditor: {
      open: false,
      route: { kind: "detail", connectionId: initialState.selectedConnectionId },
    },
    discovery: idleDiscovery(),
    editingConnectionId: null,
    pendingDraft: null,
    returnFocusId: null,
  },
  {
    id: "window-events",
    label: "Window 2",
    rootId: "root-events",
    activeActivity: "explorer",
    selectedConnectionId: "connection-prod",
    activeTargetId: null,
    openTargetIds: [],
    activeEditor: "target",
    connectionsEditor: {
      open: false,
      route: { kind: "detail", connectionId: "connection-prod" },
    },
    discovery: idleDiscovery(),
    editingConnectionId: null,
    pendingDraft: null,
    returnFocusId: null,
  },
  {
    id: "window-silo",
    label: "Window 3",
    rootId: "root-silo",
    activeActivity: "explorer",
    selectedConnectionId: "connection-silo",
    activeTargetId: null,
    openTargetIds: [],
    activeEditor: "target",
    connectionsEditor: {
      open: false,
      route: { kind: "detail", connectionId: "connection-silo" },
    },
    discovery: idleDiscovery(),
    editingConnectionId: null,
    pendingDraft: null,
    returnFocusId: null,
  },
];

export function ConnectionExplorerPrototype() {
  const [variant, setVariant] = useState<VariantKey>(readVariant);
  const [appearance, setAppearance] = useState<Appearance>("dark");
  const [state, setState] = useState<PrototypeState>(initialState);
  const [windows, setWindows] = useState<PrototypeWindowState[]>(initialWindows);
  const [activeWindowId, setActiveWindowId] = useState(initialWindows[0].id);
  const [stateVisible, setStateVisible] = useState(false);
  const overlayRef = useRef<HTMLDivElement>(null);
  const connectionsEditorHeadingRef = useRef<HTMLHeadingElement>(null);
  const stateRef = useRef(state);
  const windowsRef = useRef(windows);
  const activeWindowIdRef = useRef(activeWindowId);
  stateRef.current = state;
  windowsRef.current = windows;
  activeWindowIdRef.current = activeWindowId;

  const activeWindow = windows.find((candidate) => candidate.id === activeWindowId)
    ?? windows[0]
    ?? createBlankWindow("window-recovery", "Window 1");
  const {
    activeEditor,
    connectionsEditor,
    editingConnectionId,
    pendingDraft,
    returnFocusId,
  } = activeWindow;
  const updateActiveWindow = (
    updater: (current: PrototypeWindowState) => PrototypeWindowState,
  ) => {
    setWindows((current) => current.map((candidate) => (
      candidate.id === activeWindowId ? updater(candidate) : candidate
    )));
  };
  const updateWindowById = (
    windowId: string,
    updater: (current: PrototypeWindowState) => PrototypeWindowState,
  ) => {
    setWindows((current) => current.map((candidate) => (
      candidate.id === windowId ? updater(candidate) : candidate
    )));
  };
  const setActiveEditor: Dispatch<SetStateAction<ActiveEditor>> = (next) => {
    updateActiveWindow((current) => ({
      ...current,
      activeEditor: resolveStateAction(next, current.activeEditor),
    }));
  };
  const setConnectionsEditor: Dispatch<SetStateAction<ConnectionsEditorState>> = (next) => {
    updateActiveWindow((current) => ({
      ...current,
      connectionsEditor: resolveStateAction(next, current.connectionsEditor),
    }));
  };
  const setEditingConnectionId: Dispatch<SetStateAction<ConnectionId | null>> = (next) => {
    updateActiveWindow((current) => ({
      ...current,
      editingConnectionId: resolveStateAction(next, current.editingConnectionId),
    }));
  };
  const setPendingDraft: Dispatch<SetStateAction<ConnectionDraft | null>> = (next) => {
    updateActiveWindow((current) => ({
      ...current,
      pendingDraft: resolveStateAction(next, current.pendingDraft),
    }));
  };
  const setReturnFocusId: Dispatch<SetStateAction<string | null>> = (next) => {
    updateActiveWindow((current) => ({
      ...current,
      returnFocusId: resolveStateAction(next, current.returnFocusId),
    }));
  };

  const currentVariant = variants.find((candidate) => candidate.key === variant) ?? variants[0];
  const activeWindowRoot = activeWindow.rootId
    ? state.roots.find((root) => root.id === activeWindow.rootId) ?? null
    : null;
  const windowState: PrototypeState = {
    ...state,
    roots: activeWindowRoot ? [activeWindowRoot] : [],
    selectedConnectionId: activeWindow.selectedConnectionId,
    selectedRootId: activeWindowRoot?.id ?? "",
    activeTargetId: activeWindow.activeTargetId,
    openTargetIds: activeWindow.openTargetIds,
    discovery: activeWindow.discovery,
  };
  const renderedState = variant === "B" ? windowState : state;
  const selectedConnection = state.connections.find(
    (connection) => connection.id === renderedState.selectedConnectionId,
  ) ?? state.connections[0];
  const activeRoot = renderedState.roots.find((root) => (
    root.targets.some((target) => target.id === renderedState.activeTargetId)
  )) ?? state.roots.find((root) => (
    root.targets.some((target) => target.id === renderedState.activeTargetId)
  ));
  const activeConnection = state.connections.find(
    (connection) => connection.id === activeRoot?.connectionId,
  );
  const connectionsEditorRouteKey = connectionsEditor.route.kind === "form"
    ? `${connectionsEditor.route.kind}:${connectionsEditor.route.mode}:${connectionsEditor.route.connectionId ?? "new"}`
    : `${connectionsEditor.route.kind}:${connectionsEditor.route.connectionId ?? "none"}`;

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && state.overlay !== "none") {
        event.preventDefault();
        closeOverlay();
        return;
      }
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      if (event.defaultPrevented) return;
      const target = event.target as HTMLElement | null;
      if (target?.closest(".cxp-editor, button, a, input, textarea, select, summary, [role='tree'], [role='dialog'], [contenteditable='true']")) return;
      event.preventDefault();
      moveVariant(event.key === "ArrowRight" ? 1 : -1);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [state.overlay, variant]);

  useEffect(() => {
    if (state.overlay === "none") return;
    window.requestAnimationFrame(() => {
      overlayRef.current?.querySelector<HTMLElement>("[data-autofocus]")?.focus();
    });
  }, [state.overlay]);

  useEffect(() => {
    if (variant !== "B" || state.overlay === "none") return;
    setState((current) => ({ ...current, overlay: "none" }));
    setPendingDraft(null);
    setEditingConnectionId(null);
  }, [state.overlay, variant]);

  useEffect(() => {
    window.requestAnimationFrame(() => {
      const detail = document.querySelector<HTMLElement>(
        ".cxp-settings-editor .cxp-b__connection-detail",
      );
      if (detail) detail.scrollTop = 0;
    });
  }, [connectionsEditorRouteKey]);

  const setActiveActivity = (activity: ActivityView) => {
    updateActiveWindow((current) => ({ ...current, activeActivity: activity }));
  };

  const focusMockWindow = (windowId: string) => {
    const destination = windows.find((candidate) => candidate.id === windowId);
    if (!destination) return;
    setActiveWindowId(windowId);
    setState((current) => ({
      ...current,
      announcement: `${destination.label} focused with its path and Tabs restored.`,
      lastEvent: `Focused ${destination.id}; application-scoped Connections were unchanged.`,
    }));
    window.requestAnimationFrame(() => {
      document.getElementById(`cxp-window-tab-${windowId}`)?.focus();
    });
  };

  const newMockWindow = () => {
    const nextNumber = nextWindowNumber(windows);
    const created = {
      ...createBlankWindow(`window-${Date.now()}`, `Window ${nextNumber}`),
      selectedConnectionId: activeWindow.selectedConnectionId,
    };
    setWindows((current) => [...current, created]);
    setActiveWindowId(created.id);
    setState((current) => ({
      ...current,
      announcement: `${created.label} opened without a path.`,
      lastEvent: `Created ${created.id}; no Root, Tab, or Session was copied.`,
    }));
    window.requestAnimationFrame(() => {
      document.getElementById(`cxp-window-tab-${created.id}`)?.focus();
    });
  };

  const closeMockWindow = (windowId: string) => {
    const closingIndex = windows.findIndex((candidate) => candidate.id === windowId);
    if (closingIndex < 0) return;
    const remaining = windows.filter((candidate) => candidate.id !== windowId);
    let destinationId = activeWindowId;
    if (remaining.length === 0) {
      const replacement = createBlankWindow(`window-${Date.now()}`, "Window 1");
      setWindows([replacement]);
      setActiveWindowId(replacement.id);
      destinationId = replacement.id;
    } else if (windowId === activeWindowId) {
      const next = remaining[Math.min(closingIndex, remaining.length - 1)];
      setWindows(remaining);
      setActiveWindowId(next.id);
      destinationId = next.id;
    } else {
      setWindows(remaining);
    }
    setState((current) => ({
      ...current,
      announcement: "Mock Window closed. Application Connections and mounted path specifications remain.",
      lastEvent: `Closed ${windowId}; only that Window's runtime Root and Tabs were released.`,
    }));
    window.requestAnimationFrame(() => {
      document.getElementById(`cxp-window-tab-${destinationId}`)?.focus();
    });
  };

  const focusOrOpenRoot = (rootId: RootId) => {
    const owner = windows.find((candidate) => candidate.rootId === rootId);
    if (owner) {
      setWindows((current) => current.map((candidate) => (
        candidate.id === owner.id
          ? { ...candidate, activeActivity: "explorer" }
          : candidate
      )));
      focusMockWindow(owner.id);
      return;
    }

    if (
      activeWindow.rootId === null
      && activeWindow.openTargetIds.length === 0
      && !activeWindow.connectionsEditor.open
    ) {
      const rootConnectionId = state.roots.find((root) => root.id === rootId)?.connectionId;
      updateActiveWindow((current) => ({
        ...current,
        rootId,
        activeActivity: "explorer",
        selectedConnectionId: rootConnectionId ?? current.selectedConnectionId,
        activeTargetId: null,
      }));
      setState((current) => ({
        ...current,
        selectedRootId: rootId,
        announcement: `${rootLabel(current, rootId)} opened in ${activeWindow.label}.`,
        lastEvent: `Bound Root ${rootId} to the empty caller Window; no second Root was appended.`,
      }));
      window.requestAnimationFrame(() => {
        window.requestAnimationFrame(() => {
          const root = document.querySelector<HTMLElement>(`[data-root-focus="${rootId}"]`);
          (root ?? document.getElementById("cxp-activity-explorer"))?.focus();
        });
      });
      return;
    }

    const nextNumber = nextWindowNumber(windows);
    const created = {
      ...createBlankWindow(`window-${Date.now()}`, `Window ${nextNumber}`),
      rootId,
      selectedConnectionId: state.roots.find((root) => root.id === rootId)?.connectionId
        ?? activeWindow.selectedConnectionId,
    };
    setWindows((current) => [...current, created]);
    setActiveWindowId(created.id);
    setState((current) => ({
      ...current,
      selectedRootId: rootId,
      announcement: `${rootLabel(current, rootId)} opened in ${created.label}.`,
      lastEvent: `Opened Root ${rootId} in a new Window because the caller already owned a path or Tabs.`,
    }));
    window.requestAnimationFrame(() => {
      document.getElementById(`cxp-window-tab-${created.id}`)?.focus();
    });
  };

  const onWindowStripKeyDown = (event: ReactKeyboardEvent<HTMLElement>) => {
    if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    const currentIndex = windows.findIndex((candidate) => candidate.id === activeWindow.id);
    const nextIndex = event.key === "Home"
      ? 0
      : event.key === "End"
        ? windows.length - 1
        : (currentIndex + (event.key === "ArrowRight" ? 1 : -1) + windows.length)
          % windows.length;
    const destination = windows[nextIndex];
    if (destination) focusMockWindow(destination.id);
  };

  const onActivityKeyDown = (event: ReactKeyboardEvent<HTMLElement>) => {
    if (!["ArrowUp", "ArrowDown", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    const next: ActivityView = event.key === "Home"
      ? "explorer"
      : event.key === "End"
        ? "connections"
        : activeWindow.activeActivity === "explorer"
          ? "connections"
          : "explorer";
    setActiveActivity(next);
    window.requestAnimationFrame(() => {
      document.getElementById(`cxp-activity-${next}`)?.focus();
    });
  };

  const moveVariant = (delta: number) => {
    const index = variants.findIndex((candidate) => candidate.key === variant);
    const next = variants[(index + delta + variants.length) % variants.length];
    const url = new URL(window.location.href);
    url.searchParams.set("variant", next.key);
    window.history.replaceState({}, "", url);
    setVariant(next.key);
    setActiveEditor("target");
    setConnectionsEditor((current) => next.key === "B"
      ? current
      : {
          open: false,
          route: { kind: "detail", connectionId: state.selectedConnectionId },
        });
    setPendingDraft(null);
    setEditingConnectionId(null);
    setState((current) => ({
      ...current,
      overlay: next.key === "B" ? "none" : current.overlay,
      discovery: idleDiscovery(),
      lastEvent: `Switched to ${next.key} — ${next.name}; domain state was preserved.`,
    }));
  };

  const rememberFocus = (triggerId: string) => {
    setReturnFocusId(triggerId || null);
  };

  const focusConnectionsEditor = () => {
    window.requestAnimationFrame(() => {
      const tab = document.getElementById("cxp-connections-tab");
      if (tab instanceof HTMLElement) tab.focus();
      else connectionsEditorHeadingRef.current?.focus();
    });
  };

  const showConnectionsEditor = (
    route: ConnectionsEditorRoute,
    triggerId?: string,
  ) => {
    if (triggerId) rememberFocus(triggerId);
    updateActiveWindow((current) => ({
      ...current,
      activeActivity: "connections",
      activeEditor: "connections",
      connectionsEditor: { open: true, route },
    }));
    window.requestAnimationFrame(() => {
      const autofocus = document.querySelector<HTMLElement>(
        ".cxp-settings-editor [data-autofocus]",
      );
      if (autofocus) autofocus.focus();
      else focusConnectionsEditor();
    });
  };

  const closeConnectionsEditor = () => {
    if (connectionsEditor.route.kind === "mount") {
      if (variant === "B") {
        updateActiveWindow((current) => ({ ...current, discovery: idleDiscovery() }));
      }
      setState((current) => ({
        ...current,
        discovery: variant === "B" ? current.discovery : idleDiscovery(),
        announcement: "Mount task closed; any late Bucket Discovery result will be discarded.",
      }));
    }
    setConnectionsEditor({
      open: false,
      route: { kind: "detail", connectionId: state.selectedConnectionId },
    });
    setActiveEditor("target");
    setPendingDraft(null);
    setEditingConnectionId(null);
    window.requestAnimationFrame(() => {
      const activeTab = activeWindow.activeTargetId
        ? document.getElementById(`cxp-target-tab-${activeWindow.activeTargetId}`)
        : null;
      if (activeTab instanceof HTMLElement) activeTab.focus();
      else restoreFocus();
    });
  };

  const restoreFocus = (preferredId = returnFocusId) => {
    window.requestAnimationFrame(() => {
      if (preferredId && document.getElementById(preferredId)?.isConnected) {
        document.getElementById(preferredId)?.focus();
        return;
      }
      const fallback = document.querySelector<HTMLElement>(
        ".cxp-primary [data-focus-fallback], .cxp-primary button:not([disabled]), .cxp-activity button",
      );
      fallback?.focus();
    });
  };

  const closeOverlay = () => {
    setState((current) => ({
      ...current,
      overlay: "none",
      announcement: "Dialog closed. Focus returned to its invoking control.",
      lastEvent: "Canceled the current prototype workflow; no durable state changed.",
    }));
    setPendingDraft(null);
    setEditingConnectionId(null);
    restoreFocus();
  };

  const openOverlay = (
    overlay: Exclude<PrototypeState["overlay"], "none">,
    triggerId: string,
    connectionId?: ConnectionId | null,
  ) => {
    rememberFocus(triggerId);
    if (connectionId !== undefined) setEditingConnectionId(connectionId);
    setState((current) => ({
      ...current,
      overlay,
      announcement: `${overlayLabel(overlay)} opened.`,
      lastEvent: `Opened ${overlayLabel(overlay)} from ${triggerId || "the Explorer"}.`,
    }));
  };

  const checkConnection = (id: ConnectionId) => {
    const revision = state.connections.find((connection) => connection.id === id)?.revision ?? null;
    setState((current) => ({
      ...current,
      selectedConnectionId: id,
      connections: current.connections.map((connection) => (
        connection.id === id ? { ...connection, checkState: "checking" } : connection
      )),
      announcement: "Running local-only Connection Check.",
      lastEvent: "Check resolves one selected Source and constructs signer/transport; send count remains zero.",
    }));
    window.setTimeout(() => {
      setState((current) => {
        const currentRevision = current.connections.find(
          (connection) => connection.id === id,
        )?.revision ?? null;
        if (!revision || currentRevision !== revision) {
          return {
            ...current,
            announcement: "Late Connection Check result discarded after a Revision change.",
            lastEvent: `Local-only Check for ${revision ?? "missing"} failed exact Revision admission.`,
          };
        }
        return {
          ...current,
          connections: current.connections.map((connection) => (
            connection.id === id
              ? {
                  ...connection,
                  checkState: "idle",
                  availability: connection.availability === "unchecked"
                    ? "ready"
                    : connection.availability,
                }
              : connection
          )),
          announcement: "Local Connection Check completed. No endpoint or bucket was contacted.",
          lastEvent: "Connection Check completed with proof localConstructionOnly.",
        };
      });
    }, 650);
  };

  const retryConnection = (id: ConnectionId) => {
    const revision = state.connections.find((connection) => connection.id === id)?.revision ?? null;
    setState((current) => ({
      ...current,
      selectedConnectionId: id,
      connections: current.connections.map((connection) => (
        connection.id === id
          ? { ...connection, checkState: "checking", availability: "unchecked", endpointState: "unchecked" }
          : connection
      )),
      roots: current.roots.map((root) => (
        root.connectionId === id ? { ...root, status: "loading", error: undefined } : root
      )),
      announcement: "Retry started for future access; existing Sessions were not rebound.",
      lastEvent: "Explicit Retry started a fresh Credential Generation and bounded Root operation.",
    }));
    window.setTimeout(() => {
      setState((current) => {
        const currentRevision = current.connections.find(
          (connection) => connection.id === id,
        )?.revision ?? null;
        if (!revision || currentRevision !== revision) {
          return {
            ...current,
            announcement: "Late Retry result discarded after a Revision change.",
            lastEvent: `Retry for ${revision ?? "missing"} failed exact Revision admission.`,
          };
        }
        return {
          ...current,
          connections: current.connections.map((connection) => (
            connection.id === id
              ? { ...connection, checkState: "idle", availability: "ready", endpointState: "reachable" }
              : connection
          )),
          roots: current.roots.map((root) => (
            root.connectionId === id ? { ...root, status: "ready", error: undefined } : root
          )),
          announcement: "Retry succeeded. Mounted Roots are ready for new operations.",
          lastEvent: "Retry admitted fresh runtime state without changing Connection Revision.",
        };
      });
    }, 900);
  };

  const startDiscovery = (id: ConnectionId, page = 1) => {
    const requestId = `discovery-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
    const revision = state.connections.find((connection) => connection.id === id)?.revision ?? null;
    const ownerWindowId = activeWindowId;
    if (variant === "B") {
      updateWindowById(ownerWindowId, (current) => ({
        ...current,
        selectedConnectionId: id,
        discovery: {
          requestId,
          connectionId: id,
          revision,
          outcome: "loading",
          page,
          hasNextPage: false,
        },
      }));
      setState((current) => ({
        ...current,
        announcement: `Loading bounded Bucket Discovery page ${page} in ${activeWindow.label}.`,
        lastEvent: `Started ${requestId} for ${ownerWindowId} against exact Connection Revision ${revision ?? "missing"}.`,
      }));
      window.setTimeout(() => {
        const owner = windowsRef.current.find((candidate) => candidate.id === ownerWindowId);
        if (owner?.discovery.requestId !== requestId) return;
        const currentRevision = stateRef.current.connections.find(
          (connection) => connection.id === id,
        )?.revision ?? null;
        const stale = !revision
          || currentRevision !== revision
          || owner.discovery.revision !== revision;
        updateWindowById(ownerWindowId, (current) => current.discovery.requestId !== requestId
          ? current
          : {
              ...current,
              discovery: stale
                ? {
                    ...current.discovery,
                    requestId: null,
                    outcome: "staleDiscarded",
                    page: 0,
                    hasNextPage: false,
                  }
                : {
                    ...current.discovery,
                    requestId: null,
                    outcome: "available",
                    page,
                    hasNextPage: page === 1,
                  },
            });
        setState((current) => ({
          ...current,
          announcement: stale
            ? `Stale Bucket Discovery result discarded in ${owner.label}.`
            : `Bounded Bucket Discovery page ${page} available in ${owner.label}.`,
          lastEvent: stale
            ? `${requestId} failed Window and exact Revision admission.`
            : `${requestId} passed request, Window, and Revision admission.`,
        }));
      }, 700);
      return;
    }
    setState((current) => {
      return {
        ...current,
        selectedConnectionId: id,
        discovery: {
          requestId,
          connectionId: id,
          revision,
          outcome: "loading",
          page,
          hasNextPage: false,
        },
        announcement: `Loading bounded Bucket Discovery page ${page}.`,
        lastEvent: `Started ${requestId} against exact Connection Revision ${revision ?? "missing"}.`,
      };
    });
    window.setTimeout(() => {
      setState((current) => {
        if (current.discovery.requestId !== requestId) {
          return current;
        }
        const currentRevision = current.connections.find(
          (connection) => connection.id === id,
        )?.revision ?? null;
        if (!revision || currentRevision !== revision || current.discovery.revision !== revision) {
          return {
            ...current,
            discovery: {
              ...current.discovery,
              requestId: null,
              outcome: "staleDiscarded",
              page: 0,
              hasNextPage: false,
            },
            announcement: "Stale Bucket Discovery result discarded.",
            lastEvent: `${requestId} failed exact Connection Revision admission and its buckets were not exposed.`,
          };
        }
        return {
          ...current,
          discovery: {
            ...current.discovery,
            requestId: null,
            outcome: "available",
            page,
            hasNextPage: page === 1,
          },
          announcement: `Bounded Bucket Discovery page ${page} available.`,
          lastEvent: `${requestId} passed request and Revision admission; its opaque cursor remains process-local.`,
        };
      });
    }, 700);
  };

  const setDiscoveryOutcome = (
    id: ConnectionId,
    outcome: DiscoveryOutcome,
    page = 0,
  ) => {
    if (variant === "B") {
      const revision = state.connections.find((connection) => connection.id === id)?.revision ?? null;
      updateActiveWindow((current) => ({
        ...current,
        discovery: {
          requestId: null,
          connectionId: id,
          revision,
          outcome,
          page: outcome === "available" ? Math.max(1, page) : 0,
          hasNextPage: outcome === "available" && page === 1,
        },
      }));
      setState((current) => ({
        ...current,
        announcement: discoveryAnnouncement(outcome),
        lastEvent: outcome === "staleDiscarded"
          ? `Forced Window-local stale admission state in ${activeWindow.id}.`
          : `Window-local Bucket Discovery entered ${outcome}; manual mounting stayed enabled.`,
      }));
      return;
    }
    setState((current) => {
      const revision = current.connections.find((connection) => connection.id === id)?.revision ?? null;
      return {
        ...current,
        discovery: {
          requestId: null,
          connectionId: id,
          revision,
          outcome,
          page: outcome === "available" ? Math.max(1, page) : 0,
          hasNextPage: outcome === "available" && page === 1,
        },
        announcement: discoveryAnnouncement(outcome),
        lastEvent: outcome === "staleDiscarded"
          ? "Prototype forced the same terminal state produced by the exact Revision admission gate."
          : `Bucket Discovery entered ${outcome}. Manual mounting stayed enabled.`,
      };
    });
  };

  const commitMount = (draft: PrototypeMountDraft) => {
    const root: PrototypeRoot = {
      id: `root-prototype-${Date.now()}`,
      connectionId: draft.connectionId,
      bucket: draft.bucket.trim(),
      prefix: draft.prefix.replace(/^\/+|\/+$/g, ""),
      region: draft.region.trim(),
      status: "unchecked",
      targets: [],
    };
    setState((current) => ({
      ...current,
      roots: [...current.roots, root],
      selectedConnectionId: draft.connectionId,
      selectedRootId: root.id,
      discovery: {
        requestId: null,
        connectionId: null,
        revision: null,
        outcome: "idle",
        page: 0,
        hasNextPage: false,
      },
      announcement: `Mounted ${rootLabelFromRoot(root)} as a new Workspace Root.`,
      lastEvent: `Committed Root specification ${root.id}; Connection, Root, and future Session identities remain distinct.`,
    }));
    return root;
  };

  const actions: PrototypeActions = {
    selectConnection(id) {
      if (variant === "B") {
        updateActiveWindow((current) => ({
          ...current,
          selectedConnectionId: id,
          connectionsEditor: !current.connectionsEditor.open
            || current.connectionsEditor.route.kind === "detail"
            ? {
                ...current.connectionsEditor,
                route: { kind: "detail", connectionId: id },
              }
            : current.connectionsEditor,
        }));
      }
      setState((current) => ({
        ...current,
        selectedConnectionId: id,
        discovery: current.discovery,
        announcement: `Selected ${connectionName(current, id)} Connection.`,
        lastEvent: `Selected Connection ${id}; no Root or Session identity changed.`,
      }));
    },
    selectRoot(id) {
      if (variant === "B") {
        focusOrOpenRoot(id);
        return;
      }
      setState((current) => ({
        ...current,
        selectedRootId: id,
        announcement: `Selected mounted Root ${rootLabel(current, id)}.`,
        lastEvent: `Selected Root ${id}; its Connection remained a separate access context.`,
      }));
    },
    createConnection(triggerId) {
      if (variant === "B") {
        setEditingConnectionId(null);
        setPendingDraft(null);
        showConnectionsEditor(
          {
            kind: "form",
            mode: "create",
            connectionId: null,
            draft: defaultConnectionDraft(),
          },
          triggerId,
        );
        return;
      }
      openOverlay("connectionEditor", triggerId, null);
    },
    editConnection(id, triggerId) {
      setState((current) => ({
        ...current,
        selectedConnectionId: id,
        discovery: current.discovery,
      }));
      if (variant === "B") {
        updateActiveWindow((current) => ({
          ...current,
          selectedConnectionId: id,
          editingConnectionId: id,
          pendingDraft: null,
        }));
        const connection = state.connections.find((candidate) => candidate.id === id);
        showConnectionsEditor(
          {
            kind: "form",
            mode: "edit",
            connectionId: id,
            draft: connectionDraftFrom(connection),
          },
          triggerId,
        );
        return;
      }
      openOverlay("connectionEditor", triggerId, id);
    },
    requestDeleteConnection(id, triggerId) {
      setState((current) => ({
        ...current,
        selectedConnectionId: id,
        discovery: current.discovery,
      }));
      if (variant === "B") {
        updateActiveWindow((current) => ({
          ...current,
          selectedConnectionId: id,
          editingConnectionId: id,
        }));
        showConnectionsEditor({ kind: "delete", connectionId: id }, triggerId);
        return;
      }
      openOverlay("deleteConnection", triggerId, id);
    },
    checkConnection,
    retryConnection,
    revokePreviousRevisions(id) {
      setState((current) => ({
        ...current,
        connections: current.connections.map((connection) => (
          connection.id === id ? { ...connection, previousRevisionCount: 0 } : connection
        )),
        announcement: "Previous live Revisions revoked. Current Revision remains usable.",
        lastEvent: `Process-local revocation gate advanced for old Revisions of ${id}; late results will be discarded.`,
      }));
    },
    mountRoot(id, triggerId) {
      setState((current) => ({
        ...current,
        selectedConnectionId: id,
        discovery: variant === "B" ? current.discovery : {
            requestId: null,
            connectionId: id,
            revision: current.connections.find((connection) => connection.id === id)?.revision ?? null,
            outcome: "idle",
            page: 0,
            hasNextPage: false,
          },
      }));
      if (variant === "B") {
        updateActiveWindow((current) => ({
          ...current,
          selectedConnectionId: id,
          editingConnectionId: id,
          discovery: {
            requestId: null,
            connectionId: id,
            revision: state.connections.find((connection) => connection.id === id)?.revision ?? null,
            outcome: "idle",
            page: 0,
            hasNextPage: false,
          },
        }));
        const connection = state.connections.find((candidate) => candidate.id === id);
        showConnectionsEditor({
          kind: "mount",
          connectionId: id,
          draft: {
            connectionId: id,
            bucket: "",
            prefix: "",
            region: connection?.region === "auto" ? "us-east-1" : connection?.region ?? "us-east-1",
          },
        }, triggerId);
        return;
      }
      openOverlay("mountRoot", triggerId, id);
    },
    startDiscovery,
    setDiscoveryOutcome,
    commitMount,
    refreshRoot(id) {
      setState((current) => ({
        ...current,
        selectedRootId: id,
        roots: current.roots.map((root) => (
          root.id === id ? { ...root, status: "loading", error: undefined } : root
        )),
        announcement: "Root refresh started; prior entries and cursors are stale.",
        lastEvent: `Refresh minted a new process-local generation for Root ${id}.`,
      }));
      window.setTimeout(() => {
        setState((current) => ({
          ...current,
          roots: current.roots.map((root) => (
            root.id === id ? { ...root, status: "ready", error: undefined } : root
          )),
          announcement: "Root refresh completed with a bounded first page.",
          lastEvent: `Root ${id} admitted its new generation; previous cursors remain invalid.`,
        }));
      }, 800);
    },
    removeRoot(id, _triggerId) {
      if (variant === "B") {
        updateActiveWindow((current) => current.rootId === id
          ? { ...current, rootId: null, activeActivity: "explorer" }
          : current);
        setState((current) => ({
          ...current,
          announcement: "Path closed in this Window. Its mount specification and open Tabs remain.",
          lastEvent: `Unbound runtime Root ${id} from ${activeWindow.id}; application settings were not changed.`,
        }));
        window.requestAnimationFrame(() => {
          const activeTab = activeWindow.activeTargetId
            ? document.getElementById(`cxp-target-tab-${activeWindow.activeTargetId}`)
            : null;
          const fallback = activeTab
            ?? document.getElementById("cxp-b-empty-open-connections")
            ?? document.getElementById("cxp-activity-connections");
          fallback?.focus();
        });
        return;
      }
      setState((current) => {
        const roots = current.roots.filter((candidate) => candidate.id !== id);
        return {
          ...current,
          roots,
          selectedRootId: roots[0]?.id ?? "",
          announcement: "Mounted Root removed. Open Tabs and Sessions remain.",
          lastEvent: `Removed discovery Root ${id}; no Connection or Session was deleted.`,
        };
      });
      window.requestAnimationFrame(() => {
        const nextRoot = document.querySelector<HTMLElement>(".cxp-primary [data-root-focus]");
        if (nextRoot) nextRoot.focus();
        else restoreFocus(null);
      });
    },
    activateTarget(rootId, targetId) {
      if (variant === "B") {
        updateActiveWindow((current) => {
          const alreadyOpen = current.openTargetIds.includes(targetId);
          return {
            ...current,
            rootId,
            activeEditor: "target",
            activeTargetId: targetId,
            openTargetIds: alreadyOpen
              ? current.openTargetIds
              : [...current.openTargetIds, targetId],
          };
        });
        setState((current) => ({
          ...current,
          selectedRootId: rootId,
          announcement: activeWindow.openTargetIds.includes(targetId)
            ? "Focused the existing exact Target Revision Tab."
            : "Opened a new remote Inspection Session and File Tab.",
          lastEvent: activeWindow.openTargetIds.includes(targetId)
            ? `focusOrOpen focused existing Target ${targetId} inside ${activeWindow.id}.`
            : `Opened Target ${targetId} inside ${activeWindow.id}; other Windows were not searched.`,
        }));
        return;
      }
      setActiveEditor("target");
      setState((current) => {
        const alreadyOpen = current.openTargetIds.includes(targetId);
        return {
          ...current,
          selectedRootId: rootId,
          activeTargetId: targetId,
          openTargetIds: alreadyOpen ? current.openTargetIds : [...current.openTargetIds, targetId],
          announcement: alreadyOpen ? "Focused the existing exact Target Revision Tab." : "Opened a new remote Inspection Session and File Tab.",
          lastEvent: alreadyOpen
            ? `focusOrOpen focused existing Target ${targetId}.`
            : `focusOrOpen resolved and opened Target ${targetId} as a new revision-bound Session.`,
        };
      });
    },
    openConnectionCenter(triggerId) {
      rememberFocus(triggerId);
      if (variant === "B") {
        setActiveActivity("connections");
        window.requestAnimationFrame(() => {
          document.getElementById("cxp-activity-connections")?.focus();
        });
      }
      setState((current) => ({
        ...current,
        announcement: variant === "B"
          ? "Connections Activity opened in the Primary Sidebar."
          : "Connection Center is a presentation surface, not a new Activity Bar destination.",
        lastEvent: variant === "B"
          ? `Switched ${activeWindow.id} to the application-scoped Connections view without changing its Root or Tabs.`
          : "Opened the Connection Center from inside Explorer.",
      }));
    },
    openQuickMount(triggerId) {
      const id = selectedConnection?.id ?? state.connections[0]?.id;
      if (id) actions.mountRoot(id, triggerId);
    },
  };

  const cancelConnectionsEditorRoute = (connectionId?: ConnectionId | null) => {
    setPendingDraft(null);
    setEditingConnectionId(null);
    if (variant === "B") {
      updateActiveWindow((current) => ({ ...current, discovery: idleDiscovery() }));
    }
    setState((current) => ({
      ...current,
      discovery: variant === "B" ? current.discovery : idleDiscovery(),
      announcement: "Configuration task canceled; any late Bucket Discovery result will be discarded.",
    }));
    showConnectionsEditor({
      kind: "detail",
      connectionId: connectionId ?? activeWindow.selectedConnectionId ?? null,
    });
  };

  const saveConnectionsEditorDraft = (draft: ConnectionDraft) => {
    if (draft.source === "keychainStatic") {
      setPendingDraft(draft);
      setConnectionsEditor({
        open: true,
        route: {
          kind: "credentialHandoff",
          connectionId: editingConnectionId,
          ownerWindowId: activeWindow.id,
          taskId: `credential-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
        },
      });
      setState((current) => ({
        ...current,
        announcement: "Waiting for the macOS secure credential handoff.",
        lastEvent: "The WebView retained only non-secret draft metadata and requested one native credential Sheet.",
      }));
      focusConnectionsEditor();
      return;
    }
    const committedId = editingConnectionId ?? `connection-prototype-${Date.now()}`;
    commitConnection(draft, editingConnectionId, setState, committedId);
    setPendingDraft(null);
    setConnectionsEditor({
      open: true,
      route: { kind: "detail", connectionId: committedId },
    });
    updateActiveWindow((current) => ({ ...current, selectedConnectionId: committedId }));
    setEditingConnectionId(null);
    focusConnectionsEditor();
  };

  const completeCredentialHandoff = (ownerWindowId: string, taskId: string) => {
    const owner = windowsRef.current.find((candidate) => candidate.id === ownerWindowId);
    const route = owner?.connectionsEditor.route;
    const editingId = owner?.editingConnectionId ?? null;
    const editingStillExists = !editingId || stateRef.current.connections.some(
      (connection) => connection.id === editingId,
    );
    if (
      !owner
      || route?.kind !== "credentialHandoff"
      || route.ownerWindowId !== ownerWindowId
      || route.taskId !== taskId
      || !owner.pendingDraft
      || !editingStillExists
    ) {
      setState((current) => ({
        ...current,
        announcement: "Late native credential completion discarded after its Window task was invalidated.",
        lastEvent: `${taskId} failed owner Window, task, or Connection identity admission.`,
      }));
      return;
    }

    const committedId = editingId ?? `connection-prototype-${Date.now()}`;
    commitConnection(owner.pendingDraft, editingId, setState, committedId);
    updateWindowById(ownerWindowId, (current) => ({
      ...current,
      selectedConnectionId: committedId,
      pendingDraft: null,
      editingConnectionId: null,
      connectionsEditor: {
        open: true,
        route: { kind: "detail", connectionId: committedId },
      },
    }));
    setState((current) => ({
      ...current,
      announcement: "Native credential handoff saved a fresh opaque Credential Binding.",
      lastEvent: `${taskId} passed owner Window and task admission.`,
    }));
    if (activeWindowIdRef.current === ownerWindowId) focusConnectionsEditor();
  };

  const mountFromConnectionsEditor = (root: PrototypeRoot) => {
    const mountedRoot = commitMount({
      connectionId: root.connectionId,
      bucket: root.bucket,
      prefix: root.prefix,
      region: root.region,
    });
    setConnectionsEditor({
      open: true,
      route: { kind: "detail", connectionId: root.connectionId },
    });
    updateActiveWindow((current) => ({
      ...current,
      editingConnectionId: null,
      discovery: idleDiscovery(),
    }));
    focusOrOpenRoot(mountedRoot.id);
  };

  const invalidateConnectionAcrossWindows = (id: ConnectionId) => {
    const snapshot = stateRef.current;
    const removedRootIds = new Set(
      snapshot.roots
        .filter((root) => root.connectionId === id)
        .map((root) => root.id),
    );
    const nextConnectionId = snapshot.connections.find(
      (connection) => connection.id !== id,
    )?.id ?? "";
    setWindows((current) => current.map((candidate) => {
      const invalidatesTask = candidate.editingConnectionId === id
        || candidate.connectionsEditor.route.connectionId === id;
      return {
        ...candidate,
        rootId: candidate.rootId && removedRootIds.has(candidate.rootId)
          ? null
          : candidate.rootId,
        selectedConnectionId: candidate.selectedConnectionId === id
          ? nextConnectionId
          : candidate.selectedConnectionId,
        connectionsEditor: invalidatesTask
          ? {
              ...candidate.connectionsEditor,
              route: { kind: "detail", connectionId: nextConnectionId || null },
            }
          : candidate.connectionsEditor,
        editingConnectionId: invalidatesTask ? null : candidate.editingConnectionId,
        pendingDraft: invalidatesTask ? null : candidate.pendingDraft,
        discovery: candidate.discovery.connectionId === id
          ? idleDiscovery()
          : candidate.discovery,
      };
    }));
  };

  const resetPrototype = () => {
    setState(initialState);
    setWindows(initialWindows);
    setActiveWindowId(initialWindows[0].id);
  };

  const variantProps: VariantProps = {
    state: renderedState,
    actions,
    statusBadge,
    sourceLabel,
  };

  const openTargetIds = variant === "B" ? activeWindow.openTargetIds : state.openTargetIds;
  const activeTargetId = variant === "B" ? activeWindow.activeTargetId : state.activeTargetId;

  const VariantComponent = variant === "A" ? VariantA : variant === "B" ? VariantB : VariantC;

  return (
    <div className="cxp-root" data-appearance={appearance} data-variant={variant}>
      <header className="cxp-lab">
        <div className="cxp-lab__identity">
          <span className="cxp-prototype-badge">THROWAWAY PROTOTYPE</span>
          <div>
            <strong>Connections and single-path Windows</strong>
            <span>VS Code-style Activity + Window ownership · in-memory mock only</span>
          </div>
        </div>
        <div className="cxp-lab__controls">
          <div className="cxp-segment" role="group" aria-label="Appearance">
            <button type="button" className={appearance === "dark" ? "is-active" : ""} onClick={() => setAppearance("dark")}>Dark</button>
            <button type="button" className={appearance === "light" ? "is-active" : ""} onClick={() => setAppearance("light")}>Light</button>
          </div>
          <button type="button" className="cxp-lab__button" onClick={resetPrototype}>Reset mock state</button>
          <button type="button" className="cxp-lab__button" aria-pressed={stateVisible} onClick={() => setStateVisible((visible) => !visible)}>{stateVisible ? "Hide" : "Show"} state</button>
        </div>
        <div className="cxp-lab__variant">
          <strong>{currentVariant.key} — {currentVariant.name}</strong>
          <span>{currentVariant.stance}</span>
        </div>
      </header>

      {variant === "B" ? (
        <nav className="cxp-window-strip" aria-label="Mock Windows">
          <span className="cxp-window-strip__label">PROTOTYPE WINDOWS</span>
          <div
            className="cxp-window-strip__list"
            role="tablist"
            aria-label="Mock Windows"
            onKeyDown={onWindowStripKeyDown}
          >
            {windows.map((candidate) => {
              const root = candidate.rootId
                ? state.roots.find((item) => item.id === candidate.rootId)
                : null;
              const selected = candidate.id === activeWindow.id;
              return (
                <div key={candidate.id} className="cxp-window-strip__group">
                  <button
                    id={`cxp-window-tab-${candidate.id}`}
                    className={`cxp-window-strip__tab${selected ? " is-active" : ""}`}
                    type="button"
                    role="tab"
                    aria-selected={selected}
                    tabIndex={selected ? 0 : -1}
                    onClick={() => focusMockWindow(candidate.id)}
                  >
                    <span className="cxp-window-strip__icon" aria-hidden="true">▣</span>
                    <span className="cxp-window-strip__copy">
                      <strong>{candidate.label}</strong>
                      <span>{root ? rootLabelFromRoot(root) : "No Path Open"}</span>
                    </span>
                    <span className={`cxp-window-strip__status${root?.status === "ready" ? " is-ready" : root ? " is-warning" : ""}`} aria-hidden="true" />
                  </button>
                  <button
                    className="cxp-window-strip__close"
                    type="button"
                    aria-label={`Close ${candidate.label}`}
                    onClick={() => closeMockWindow(candidate.id)}
                  >×</button>
                </div>
              );
            })}
          </div>
          <button className="cxp-window-strip__new" type="button" onClick={newMockWindow}>＋ New Window</button>
        </nav>
      ) : null}

      <section
        className="cxp-window"
        aria-label="Prisena Workbench prototype"
        data-window-active="true"
        data-window-id={variant === "B" ? activeWindow.id : undefined}
      >
        <header className="cxp-titlebar">
          <div className="cxp-traffic" aria-hidden="true"><i /><i /><i /></div>
          <span>
            Prisena — {variant === "B"
              ? `${activeWindowRoot ? rootLabelFromRoot(activeWindowRoot) : "No Path Open"} — ${activeWindow.label}`
              : "remote-inspection-prototype"}
          </span>
          <div className="cxp-titlebar__actions"><span>⌘P</span><span>Layout</span></div>
        </header>

        <div className="cxp-workbench">
          <nav
            className="cxp-activity"
            aria-label="Activity Bar"
            role={variant === "B" ? "tablist" : undefined}
            aria-orientation={variant === "B" ? "vertical" : undefined}
            onKeyDown={variant === "B" ? onActivityKeyDown : undefined}
          >
            <button
              id="cxp-activity-explorer"
              type="button"
              className={`cxp-activity__icon${variant !== "B" || activeWindow.activeActivity === "explorer" ? " is-active" : ""}`}
              aria-label="Explorer"
              aria-current={variant !== "B" || activeWindow.activeActivity === "explorer" ? "page" : undefined}
              role={variant === "B" ? "tab" : undefined}
              aria-selected={variant === "B" ? activeWindow.activeActivity === "explorer" : undefined}
              tabIndex={variant === "B" && activeWindow.activeActivity !== "explorer" ? -1 : 0}
              onClick={() => variant === "B" && setActiveActivity("explorer")}
            >
              <span aria-hidden="true">▱</span>
            </button>
            {variant === "B" ? (
              <button
                id="cxp-activity-connections"
                type="button"
                className={`cxp-activity__icon${activeWindow.activeActivity === "connections" ? " is-active" : ""}`}
                aria-label="Connections"
                role="tab"
                aria-selected={activeWindow.activeActivity === "connections"}
                tabIndex={activeWindow.activeActivity === "connections" ? 0 : -1}
                onClick={() => setActiveActivity("connections")}
              >
                <span aria-hidden="true">⌁</span>
                <span className="cxp-activity__badge" aria-hidden="true">{state.connections.length}</span>
              </button>
            ) : null}
          </nav>
          <aside className="cxp-primary" aria-label="Primary Sidebar">
            {variant === "B" && activeWindow.activeActivity === "connections" ? (
              <ConnectionsSidebar
                state={{ ...state, selectedConnectionId: activeWindow.selectedConnectionId }}
                activeWindow={activeWindow}
                windows={windows}
                actions={actions}
                onOpenEditor={(route, triggerId) => showConnectionsEditor(route, triggerId)}
                onOpenRoot={focusOrOpenRoot}
              />
            ) : (
              <VariantComponent {...variantProps} />
            )}
          </aside>
          <section className="cxp-editor" aria-label="Editor">
            <header className="cxp-tabs" aria-label="Editor Tabs">
              {openTargetIds.length === 0 && !connectionsEditor.open ? <span className="cxp-tab is-active">Welcome</span> : openTargetIds.map((id) => (
                <button
                  key={id}
                  id={`cxp-target-tab-${id}`}
                  type="button"
                  className={`cxp-tab${activeEditor === "target" && activeTargetId === id ? " is-active" : ""}`}
                  data-editor-tab={id}
                  aria-selected={activeEditor === "target" && activeTargetId === id}
                  onClick={() => {
                    setActiveEditor("target");
                    if (variant === "B") {
                      updateActiveWindow((current) => ({ ...current, activeEditor: "target", activeTargetId: id }));
                    }
                    setState((current) => ({
                      ...current,
                      activeTargetId: variant === "B" ? current.activeTargetId : id,
                      lastEvent: `Focused open Tab for ${id} in ${variant === "B" ? activeWindow.id : "the prototype"}.`,
                    }));
                  }}
                >
                  {targetName(state, id)}
                </button>
              ))}
              {connectionsEditor.open ? (
                <div className={`cxp-tab cxp-tab--utility${activeEditor === "connections" ? " is-active" : ""}`}>
                  <button
                    id="cxp-connections-tab"
                    className="cxp-tab__label"
                    type="button"
                    aria-label="Focus Connections Editor"
                    onClick={() => {
                      setActiveEditor("connections");
                      focusConnectionsEditor();
                    }}
                  >
                    <span aria-hidden="true">⚙</span>
                    Connections
                  </button>
                  <button
                    className="cxp-tab__close"
                    type="button"
                    aria-label="Close Connections Editor"
                    onClick={closeConnectionsEditor}
                  >×</button>
                </div>
              ) : null}
            </header>
            {connectionsEditor.open ? (
              <div
                className="cxp-editor__body cxp-editor__body--settings"
                hidden={activeEditor !== "connections"}
                aria-hidden={activeEditor !== "connections" ? true : undefined}
              >
                <ConnectionsEditor
                  state={{
                    ...state,
                    selectedConnectionId: activeWindow.selectedConnectionId,
                    discovery: activeWindow.discovery,
                  }}
                  route={connectionsEditor.route}
                  actions={actions}
                  headingRef={connectionsEditorHeadingRef}
                  pendingDraft={pendingDraft}
                  onRouteChange={(route) => setConnectionsEditor({ open: true, route })}
                  onCancelRoute={cancelConnectionsEditorRoute}
                  onSaveDraft={saveConnectionsEditorDraft}
                  onBackFromCredential={() => {
                    setConnectionsEditor({
                      open: true,
                      route: {
                        kind: "form",
                        mode: editingConnectionId ? "edit" : "create",
                        connectionId: editingConnectionId,
                        draft: pendingDraft ?? connectionDraftFrom(
                          state.connections.find((connection) => connection.id === editingConnectionId),
                        ),
                      },
                    });
                    focusConnectionsEditor();
                  }}
                  onCompleteCredential={completeCredentialHandoff}
                  onDelete={(id) => {
                    invalidateConnectionAcrossWindows(id);
                    deleteConnection(id, setState);
                    setEditingConnectionId(null);
                    setConnectionsEditor({ open: true, route: { kind: "detail", connectionId: null } });
                    focusConnectionsEditor();
                  }}
                  onMount={mountFromConnectionsEditor}
                  onDiscovery={(id, outcome, page = 0) => {
                    if (outcome === "loading") startDiscovery(id, Math.max(1, page));
                    else setDiscoveryOutcome(id, outcome, page);
                  }}
                />
              </div>
            ) : null}
              <div className="cxp-editor__body" hidden={activeEditor !== "target"} aria-hidden={activeEditor !== "target" ? true : undefined}>
                {variant === "B" && activeWindow.rootId === null && openTargetIds.length === 0 ? (
                  <section className="cxp-window-empty">
                    <div className="cxp-window-empty__card">
                      <span className="cxp-window-empty__icon" aria-hidden="true">▣</span>
                      <span className="cxp-window-empty__eyebrow">{activeWindow.label.toUpperCase()}</span>
                      <h1>No Path Open</h1>
                      <p>This Window owns no Workspace Root. Open a mounted path here from Connections, or create another Window without changing this one.</p>
                      <div className="cxp-window-empty__actions">
                        <button className="is-primary" type="button" onClick={() => setActiveActivity("connections")}>Open Connections</button>
                        <button type="button" onClick={newMockWindow}>New Window</button>
                      </div>
                      <p className="cxp-window-empty__hint">One Prisena Window binds zero or one local folder or remote bucket/prefix path.</p>
                    </div>
                  </section>
                ) : (
                  <>
                    <div className="cxp-breadcrumb">Workspace › Remote target › {activeTargetId ? targetName(state, activeTargetId) : "Welcome"}</div>
                    <article className="cxp-editor-card">
                      <span className="cxp-kicker">Existing Editor remains target-owned</span>
                      <h1>{activeTargetId ? targetName(state, activeTargetId) : "Inspect the current Window path"}</h1>
                      {activeConnection?.transport === "http" ? (
                        <div className="cxp-editor-warning" role="alert">
                          <strong>HTTP transport</strong>
                          <span>{activeConnection.name} sends this Target's future object reads without transport encryption.</span>
                        </div>
                      ) : null}
                      <p>{variant === "B" ? "This Window owns one path and its own Target Tabs. Connections are application-wide, with configuration kept in this Window's reusable Editor Tab." : "Connection management stays in Explorer. Opening a remote Target creates or focuses a revision-bound File Tab; it never turns the Connection or Mounted Root into an Editor Tab."}</p>
                      <dl>
                        <div><dt>Window</dt><dd>{variant === "B" ? activeWindow.label : "Prototype"}</dd></div>
                        <div><dt>Active target</dt><dd>{activeTargetId ?? "None"}</dd></div>
                        <div><dt>Open Tabs</dt><dd>{openTargetIds.length}</dd></div>
                        <div><dt>Last transition</dt><dd>{state.lastEvent}</dd></div>
                      </dl>
                    </article>
                  </>
                )}
              </div>
          </section>
          <aside className="cxp-secondary" aria-label="Outline">
            {activeEditor === "connections" && connectionsEditor.open ? (
              <><header><span>OUTLINE</span><strong>Connections</strong></header><p>Access</p><p>Mounted Roots</p><p>Revisions</p><p>Delete</p></>
            ) : (
              <><header><span>OUTLINE</span><strong>Active Tab</strong></header><p>Overview</p><p>Schema</p><p>Row Groups</p><p>Query</p></>
            )}
          </aside>
          <section className="cxp-panel" aria-label="Evidence panel">
            {activeEditor === "connections" && connectionsEditor.open ? (
              <><header><strong>Problems</strong><span>Output</span></header><p>Configuration messages stay inline above; no modal owns this surface.</p></>
            ) : (
              <><header><strong>Evidence</strong><span>Preview</span><span>Run Result</span></header><p>Prototype actions create no native evidence. This region remains owned by the active Tab.</p></>
            )}
          </section>
        </div>

        <footer className="cxp-statusbar">
          <span>{variant === "B"
            ? `${activeWindow.label} · ${activeWindowRoot ? rootLabelFromRoot(activeWindowRoot) : "No Path Open"}`
            : "Explorer · discovery only"}</span>
          <span aria-live="polite">{state.announcement}</span>
          <span>{state.connections.length}/256 Connections · {state.roots.length} mounted paths · {variant === "B" ? `${windows.length} Windows` : "single mock shell"}</span>
        </footer>
      </section>

      {stateVisible ? (
        <StateInspector
          state={state}
          activeEditor={activeEditor}
          connectionsEditor={connectionsEditor}
          editingConnectionId={editingConnectionId}
          pendingDraft={pendingDraft}
          returnFocusId={returnFocusId}
          windows={windows}
          activeWindowId={activeWindow.id}
        />
      ) : null}
      {variant !== "B" && state.overlay !== "none" ? (
        <Overlay
          ref={overlayRef}
          state={state}
          editingConnectionId={editingConnectionId}
          pendingDraft={pendingDraft}
          onPendingDraft={setPendingDraft}
          onClose={closeOverlay}
          onSaveDraft={(draft) => {
            if (draft.source === "keychainStatic") {
              setPendingDraft(draft);
              setState((current) => ({ ...current, overlay: "nativeCredential", announcement: "Native credential Sheet requested." }));
            } else {
              commitConnection(draft, editingConnectionId, setState);
              setState((current) => ({ ...current, overlay: "none" }));
              restoreFocus();
            }
          }}
          onSaveNative={() => {
            if (pendingDraft) commitConnection(pendingDraft, editingConnectionId, setState);
            setPendingDraft(null);
            setState((current) => ({ ...current, overlay: "none", announcement: "Native Sheet saved a fresh opaque Credential Binding." }));
            restoreFocus();
          }}
          onDelete={() => {
            if (editingConnectionId) {
              invalidateConnectionAcrossWindows(editingConnectionId);
              deleteConnection(editingConnectionId, setState);
            }
            setEditingConnectionId(null);
            setState((current) => ({ ...current, overlay: "none" }));
            restoreFocus(null);
          }}
          onMount={(root) => {
            setState((current) => ({
              ...current,
              roots: [...current.roots, root],
              selectedRootId: root.id,
              overlay: "none",
              discovery: {
                requestId: null,
                connectionId: null,
                revision: null,
                outcome: "idle",
                page: 0,
                hasNextPage: false,
              },
              announcement: `Mounted ${rootLabelFromRoot(root)} as a new Workspace Root.`,
              lastEvent: `Durable Mount specification created; runtime Root ${root.id} is unchecked until used.`,
            }));
            restoreFocus();
          }}
          onDiscovery={(outcome, page = 0) => {
            const id = editingConnectionId ?? selectedConnection?.id;
            if (!id) return;
            if (outcome === "loading") startDiscovery(id, Math.max(1, page));
            else setDiscoveryOutcome(id, outcome, page);
          }}
        />
      ) : null}

      <PrototypeSwitcher
        current={currentVariant}
        onPrevious={() => moveVariant(-1)}
        onNext={() => moveVariant(1)}
        className="cxp-switcher"
      />
    </div>
  );
}

function ConnectionsSidebar({
  state,
  activeWindow,
  windows,
  actions,
  onOpenEditor,
  onOpenRoot,
}: {
  state: PrototypeState;
  activeWindow: PrototypeWindowState;
  windows: PrototypeWindowState[];
  actions: PrototypeActions;
  onOpenEditor(route: ConnectionsEditorRoute, triggerId: string): void;
  onOpenRoot(rootId: RootId): void;
}) {
  const selected = state.connections.find(
    (connection) => connection.id === state.selectedConnectionId,
  ) ?? state.connections[0] ?? null;
  const mountedRoots = selected
    ? state.roots.filter((root) => root.connectionId === selected.id)
    : [];

  return (
    <section className="cxp-connections-view" aria-labelledby="cxp-connections-view-title">
      <header className="cxp-connections-view__header">
        <div className="cxp-connections-view__heading">
          <span className="cxp-connections-view__eyebrow">APPLICATION</span>
          <h2 id="cxp-connections-view-title">Connections</h2>
          <p>Shared access and mounted paths</p>
        </div>
        <button
          id="cxp-connections-view-new"
          className="is-primary"
          type="button"
          onClick={() => actions.createConnection("cxp-connections-view-new")}
        >＋ New</button>
      </header>

      <div className="cxp-connections-view__body">
        <section className="cxp-connections-view__section">
          <div className="cxp-connections-view__section-heading">
            <strong>Saved Connections</strong>
            <span>{state.connections.length}/256</span>
          </div>
          <ul className="cxp-connections-view__connection-list">
            {state.connections.map((connection) => {
              const isSelected = selected?.id === connection.id;
              return (
                <li
                  key={connection.id}
                  className={`cxp-connections-view__connection${isSelected ? " is-selected" : ""}`}
                >
                  <button
                    className="cxp-connections-view__connection-button"
                    type="button"
                    aria-current={isSelected ? "page" : undefined}
                    onClick={() => actions.selectConnection(connection.id)}
                  >
                    <span className="cxp-connections-view__mark" aria-hidden="true">S3</span>
                    <span className="cxp-connections-view__connection-copy">
                      <strong>{connection.name}</strong>
                      <small>{connection.endpoint}</small>
                      <span className="cxp-connections-view__meta">
                        {statusBadge(connection.availability)}
                        <span>rev {connection.revision}</span>
                        {connection.transport === "http" ? <span>HTTP</span> : null}
                      </span>
                    </span>
                  </button>
                  <button
                    type="button"
                    aria-label={`Check ${connection.name}`}
                    disabled={connection.checkState === "checking"}
                    onClick={() => isRetryable(connection.availability)
                      ? actions.retryConnection(connection.id)
                      : actions.checkConnection(connection.id)}
                  >{connection.checkState === "checking" ? "…" : "↻"}</button>
                </li>
              );
            })}
          </ul>
        </section>

        {selected ? (
          <section className="cxp-connections-view__detail">
            <div className="cxp-connections-view__detail-header">
              <div>
                <h3>{selected.name}</h3>
                <p>Revision {selected.revision} · {sourceLabel(selected.source)}</p>
              </div>
              <div className="cxp-connections-view__detail-actions">
                <button
                  id={`cxp-connections-view-manage-${selected.id}`}
                  type="button"
                  onClick={() => onOpenEditor(
                    { kind: "detail", connectionId: selected.id },
                    `cxp-connections-view-manage-${selected.id}`,
                  )}
                >Manage</button>
                <button
                  id={`cxp-connections-view-mount-${selected.id}`}
                  className="is-primary"
                  type="button"
                  onClick={() => actions.mountRoot(
                    selected.id,
                    `cxp-connections-view-mount-${selected.id}`,
                  )}
                >＋ Path</button>
              </div>
            </div>

            {selected.transport === "http" ? (
              <div className="cxp-connections-view__http-warning">
                <strong>HTTP</strong>
                <span>Cleartext transport stays visible wherever this Revision is used.</span>
              </div>
            ) : null}

            <div className="cxp-connections-view__section-heading">
              <strong>Mounted paths</strong>
              <span>{mountedRoots.length}</span>
            </div>
            <ul className="cxp-connections-view__root-list">
              {mountedRoots.map((root) => {
                const owner = windows.find((candidate) => candidate.rootId === root.id);
                const currentOwner = owner?.id === activeWindow.id;
                const canBindHere = activeWindow.rootId === null
                  && activeWindow.openTargetIds.length === 0
                  && !activeWindow.connectionsEditor.open;
                const actionLabel = owner
                  ? currentOwner
                    ? "Current Window"
                    : `Focus ${owner.label}`
                  : canBindHere
                    ? "Open in This Window"
                    : "Open in New Window";
                return (
                  <li key={root.id} className="cxp-connections-view__root">
                    <span className="cxp-connections-view__root-icon" aria-hidden="true">☁</span>
                    <span className="cxp-connections-view__root-copy">
                      <strong>{rootLabelFromRoot(root)}</strong>
                      <small>{root.region} · {statusLabel(root.status)}</small>
                    </span>
                    <div className="cxp-connections-view__root-actions">
                      <button
                        type="button"
                        disabled={currentOwner}
                        onClick={() => onOpenRoot(root.id)}
                      >{actionLabel}</button>
                    </div>
                  </li>
                );
              })}
              {mountedRoots.length === 0 ? (
                <li className="cxp-connections-view__empty">
                  <strong>No mounted paths</strong>
                  <p>Create one from this Connection. The path opens in this empty Window or in a new Window.</p>
                </li>
              ) : null}
            </ul>
          </section>
        ) : (
          <div className="cxp-connections-view__empty">
            <strong>No Connections</strong>
            <p>Create the first reusable access configuration.</p>
          </div>
        )}
      </div>

      <footer className="cxp-connections-view__footer">
        <span>Application-wide registry</span>
        <span>{windows.length} open Windows</span>
      </footer>
    </section>
  );
}

function ConnectionsEditor({
  state,
  route,
  actions,
  headingRef,
  pendingDraft,
  onRouteChange,
  onCancelRoute,
  onSaveDraft,
  onBackFromCredential,
  onCompleteCredential,
  onDelete,
  onMount,
  onDiscovery,
}: {
  state: PrototypeState;
  route: ConnectionsEditorRoute;
  actions: PrototypeActions;
  headingRef: RefObject<HTMLHeadingElement | null>;
  pendingDraft: ConnectionDraft | null;
  onRouteChange(route: ConnectionsEditorRoute): void;
  onCancelRoute(connectionId?: ConnectionId | null): void;
  onSaveDraft(draft: ConnectionDraft): void;
  onBackFromCredential(): void;
  onCompleteCredential(ownerWindowId: string, taskId: string): void;
  onDelete(id: ConnectionId): void;
  onMount(root: PrototypeRoot): void;
  onDiscovery(id: ConnectionId, outcome: DiscoveryOutcome, page?: number): void;
}) {
  const routeConnection = state.connections.find(
    (connection) => connection.id === route.connectionId,
  );
  const selectedConnection = route.kind === "form" && route.mode === "create"
    ? null
    : routeConnection ?? state.connections.find(
      (connection) => connection.id === state.selectedConnectionId,
    ) ?? state.connections[0] ?? null;

  return (
    <section className="cxp-settings-editor" aria-labelledby="cxp-connections-editor-heading">
      <header className="cxp-settings-editor__header">
        <div className="cxp-settings-editor__title">
          <span className="cxp-kicker">WORKBENCH SETTINGS</span>
          <h1 id="cxp-connections-editor-heading" ref={headingRef} tabIndex={-1}>Connections</h1>
          <p>Reusable access configurations for mounted remote Roots. Secrets never enter this Editor Tab.</p>
        </div>
        <div className="cxp-settings-editor__actions">
          <span>{state.connections.length}/256</span>
          <button
            id="cxp-settings-new-connection"
            className="cxp-b__primary-button"
            type="button"
            data-connection-create="true"
            onClick={() => actions.createConnection("cxp-settings-new-connection")}
          >＋ New Connection</button>
        </div>
      </header>

      <div className="cxp-settings-editor__layout">
        <nav className="cxp-b__connection-master" aria-label="Connection configurations">
          <header className="cxp-b__master-header">
            <strong>Connections</strong>
            <span>Saved locally</span>
          </header>
          {state.connections.length === 0 ? (
            <div className="cxp-settings-editor__master-empty">
              <strong>No Connections</strong>
              <p>Create one, check its local setup, then mount a Root.</p>
            </div>
          ) : (
            <ul className="cxp-b__connection-list">
              {state.connections.map((connection) => {
                const selected = selectedConnection?.id === connection.id
                  && !(route.kind === "form" && route.mode === "create");
                const retry = isRetryable(connection.availability);
                return (
                  <li
                    key={connection.id}
                    className={selected
                      ? "cxp-b__connection-item cxp-b__connection-item--selected"
                      : "cxp-b__connection-item"}
                  >
                    <button
                      className="cxp-b__connection-select"
                      type="button"
                      aria-current={selected ? "page" : undefined}
                      data-connection-id={connection.id}
                      onClick={() => actions.selectConnection(connection.id)}
                    >
                      <span className="cxp-b__connection-mark" aria-hidden="true">S3</span>
                      <span className="cxp-b__connection-copy">
                        <strong>{connection.name}</strong>
                        <small>{connection.endpoint}</small>
                        <span className="cxp-b__connection-meta">
                          {statusBadge(connection.availability)}
                          <span>rev {connection.revision}</span>
                        </span>
                      </span>
                      {connection.transport === "http" ? (
                        <span className="cxp-b__http-mark" aria-label="HTTP transport warning">!</span>
                      ) : null}
                    </button>
                    <button
                      className="cxp-b__connection-check"
                      type="button"
                      disabled={connection.checkState === "checking"}
                      aria-label={`${retry ? "Retry" : "Check"} ${connection.name}`}
                      onClick={() => {
                        if (retry) actions.retryConnection(connection.id);
                        else actions.checkConnection(connection.id);
                      }}
                    >
                      {connection.checkState === "checking" ? "Checking…" : retry ? "Retry" : "Check"}
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </nav>

        <main className="cxp-b__connection-detail">
          {route.kind === "form" ? (
            <ConnectionForm
              key={`${route.mode}-${route.connectionId ?? "new"}`}
              connection={route.mode === "edit" ? routeConnection ?? null : null}
              draft={route.draft}
              onDraftChange={(draft) => onRouteChange({ ...route, draft })}
              onCancel={() => onCancelRoute(route.connectionId)}
              onSave={onSaveDraft}
            />
          ) : route.kind === "credentialHandoff" ? (
            <NativeCredentialSheet
              connectionName={pendingDraft?.name ?? routeConnection?.name ?? "Connection"}
              onBack={onBackFromCredential}
              onSave={() => onCompleteCredential(route.ownerWindowId, route.taskId)}
            />
          ) : route.kind === "mount" ? (
            routeConnection ? (
              <MountRootDialog
                state={state}
                connection={routeConnection}
                draft={route.draft}
                onDraftChange={(draft) => onRouteChange({ ...route, draft })}
                onCancel={() => onCancelRoute(routeConnection.id)}
                onMount={onMount}
                onDiscovery={(outcome, page) => onDiscovery(routeConnection.id, outcome, page)}
              />
            ) : <MissingConnection onBack={() => onCancelRoute(null)} />
          ) : route.kind === "delete" ? (
            <DeleteDialog
              connection={routeConnection ?? null}
              rootCount={state.roots.filter((root) => root.connectionId === route.connectionId).length}
              onCancel={() => onCancelRoute(route.connectionId)}
              onDelete={() => onDelete(route.connectionId)}
            />
          ) : selectedConnection ? (
            <ConnectionDetail
              state={state}
              connection={selectedConnection}
              actions={actions}
            />
          ) : (
            <div className="cxp-settings-editor__empty">
              <span className="cxp-kicker">CONNECTIONS</span>
              <h2>Create the first Connection</h2>
              <p>Then check its local setup and mount a remote Root into Explorer.</p>
              <button
                id="cxp-settings-empty-new"
                className="cxp-b__primary-button"
                type="button"
                onClick={() => actions.createConnection("cxp-settings-empty-new")}
              >New Connection</button>
            </div>
          )}
        </main>
      </div>
    </section>
  );
}

function ConnectionDetail({
  state,
  connection,
  actions,
}: {
  state: PrototypeState;
  connection: PrototypeConnection;
  actions: PrototypeActions;
}) {
  const mountedRoots = state.roots.filter((root) => root.connectionId === connection.id);
  return (
    <article className="cxp-settings-editor__detail">
      <header className="cxp-b__detail-header">
        <div className="cxp-b__detail-identity">
          <span className="cxp-b__eyebrow">CONNECTION · REVISION {connection.revision}</span>
          <h3>{connection.name}</h3>
          <div className="cxp-b__detail-status">
            {statusBadge(connection.availability)}
            <span>{connection.checkState === "checking" ? "Local check in progress" : "Local check idle"}</span>
          </div>
        </div>
        <div className="cxp-b__detail-actions">
          <button
            type="button"
            disabled={connection.checkState === "checking"}
            onClick={() => actions.checkConnection(connection.id)}
          >{connection.checkState === "checking" ? "Checking…" : "Check local setup"}</button>
          {isRetryable(connection.availability) ? (
            <button
              className="cxp-b__primary-button"
              type="button"
              disabled={connection.checkState === "checking"}
              onClick={() => actions.retryConnection(connection.id)}
            >Retry access</button>
          ) : null}
          <button
            id={`cxp-settings-edit-${connection.id}`}
            type="button"
            onClick={() => actions.editConnection(connection.id, `cxp-settings-edit-${connection.id}`)}
          >Edit</button>
        </div>
      </header>

      {connection.transport === "http" ? (
        <div className="cxp-b__http-warning" role="alert">
          <span className="cxp-b__warning-icon" aria-hidden="true">!</span>
          <div><strong>Unencrypted HTTP transport</strong><p>Requests, object names, and object bytes can be observed or changed in transit. Use only for a trusted endpoint.</p></div>
        </div>
      ) : null}

      <section className="cxp-b__detail-section" aria-labelledby="cxp-settings-access-heading">
        <div className="cxp-b__section-heading">
          <div><span className="cxp-b__eyebrow">CURRENT REVISION</span><h4 id="cxp-settings-access-heading">Access configuration</h4></div>
          <span className="cxp-b__revision-chip">rev {connection.revision}</span>
        </div>
        <dl className="cxp-b__definition-grid">
          <div><dt>Endpoint</dt><dd>{connection.endpoint}</dd></div>
          <div><dt>Endpoint observation</dt><dd>{endpointStateLabel(connection.endpointState)}</dd></div>
          <div><dt>Region</dt><dd>{connection.region}</dd></div>
          <div><dt>Transport</dt><dd>{connection.transport.toUpperCase()}</dd></div>
          <div><dt>Credential source</dt><dd>{sourceLabel(connection.source)}</dd></div>
          {connection.profileName ? <div><dt>Profile</dt><dd>{connection.profileName}</dd></div> : null}
        </dl>
        <p className="cxp-b__secret-note">Secret values are never rendered here and never enter the WebView.</p>
      </section>

      <section className="cxp-b__detail-section" aria-labelledby="cxp-settings-roots-heading">
        <div className="cxp-b__section-heading">
          <div><span className="cxp-b__eyebrow">DISCOVERY SURFACES</span><h4 id="cxp-settings-roots-heading">Mounted Roots</h4></div>
          <button
            id={`cxp-settings-mount-${connection.id}`}
            className="cxp-b__primary-button"
            type="button"
            onClick={() => actions.mountRoot(connection.id, `cxp-settings-mount-${connection.id}`)}
          >＋ Mount Root</button>
        </div>
        <p className="cxp-b__section-explainer">A Root references this access context while owning its bucket, prefix, region, and discovery generation.</p>
        <ul className="cxp-b__mounted-root-list">
          {mountedRoots.map((root) => (
            <li key={root.id}>
              <span aria-hidden="true">☁</span>
              <span className="cxp-b__mounted-root-copy"><strong>{rootLabelFromRoot(root)}</strong><small>{root.region} · {root.targets.length} targets</small></span>
              {statusBadge(root.status)}
              <button
                type="button"
                onClick={() => {
                  actions.selectRoot(root.id);
                  window.requestAnimationFrame(() => {
                    document.querySelector<HTMLElement>(`[data-root-focus="${root.id}"]`)?.focus();
                  });
                }}
              >Reveal</button>
            </li>
          ))}
          {mountedRoots.length === 0 ? (
            <li className="cxp-b__no-mounted-roots"><strong>No mounted Roots</strong><span>This Connection stays out of Explorer until a Root is mounted.</span></li>
          ) : null}
        </ul>
      </section>

      <section className="cxp-b__detail-section cxp-b__detail-section--history" aria-labelledby="cxp-settings-history-heading">
        <div>
          <span className="cxp-b__eyebrow">REVOCATION</span>
          <h4 id="cxp-settings-history-heading">Previous revisions</h4>
          <p>{connection.previousRevisionCount === 0 ? "No previous revisions hold live in-process access." : `${connection.previousRevisionCount} previous revision${connection.previousRevisionCount === 1 ? "" : "s"} may still hold in-process access.`}</p>
        </div>
        <button type="button" disabled={connection.previousRevisionCount === 0} onClick={() => actions.revokePreviousRevisions(connection.id)}>Revoke previous revisions</button>
      </section>

      <section className="cxp-b__danger-zone" aria-labelledby="cxp-settings-danger-heading">
        <div><h4 id="cxp-settings-danger-heading">Delete Connection</h4><p>Confirmation replaces this detail inline; no modal or overlay opens.</p></div>
        <button
          id={`cxp-settings-delete-${connection.id}`}
          className="cxp-b__danger-button"
          type="button"
          onClick={() => actions.requestDeleteConnection(connection.id, `cxp-settings-delete-${connection.id}`)}
        >Delete Connection…</button>
      </section>
    </article>
  );
}

function MissingConnection({ onBack }: { onBack(): void }) {
  return <div className="cxp-settings-editor__empty"><strong>Connection no longer exists</strong><p>Its editor route was invalidated.</p><button type="button" onClick={onBack}>Back to Connections</button></div>;
}

function Overlay({
  state,
  editingConnectionId,
  pendingDraft,
  onPendingDraft,
  onClose,
  onSaveDraft,
  onSaveNative,
  onDelete,
  onMount,
  onDiscovery,
  ref,
}: {
  state: PrototypeState;
  editingConnectionId: ConnectionId | null;
  pendingDraft: ConnectionDraft | null;
  onPendingDraft(value: ConnectionDraft | null): void;
  onClose(): void;
  onSaveDraft(draft: ConnectionDraft): void;
  onSaveNative(): void;
  onDelete(): void;
  onMount(root: PrototypeRoot): void;
  onDiscovery(outcome: DiscoveryOutcome, page?: number): void;
  ref: RefObject<HTMLDivElement | null>;
}) {
  const connection = state.connections.find((candidate) => candidate.id === editingConnectionId) ?? null;
  let content: ReactNode;
  if (state.overlay === "connectionEditor") {
    content = <ConnectionForm connection={connection} onCancel={onClose} onSave={onSaveDraft} />;
  } else if (state.overlay === "nativeCredential") {
    content = (
      <NativeCredentialSheet
        connectionName={pendingDraft?.name ?? "Connection"}
        onBack={() => {
          onPendingDraft(null);
          onClose();
        }}
        onSave={onSaveNative}
      />
    );
  } else if (state.overlay === "mountRoot") {
    content = connection ? <MountRootDialog state={state} connection={connection} onCancel={onClose} onMount={onMount} onDiscovery={onDiscovery} /> : null;
  } else {
    content = <DeleteDialog connection={connection} rootCount={state.roots.filter((root) => root.connectionId === connection?.id).length} onCancel={onClose} onDelete={onDelete} />;
  }
  return (
    <div className="cxp-overlay" role="presentation">
      <div
        className="cxp-dialog"
        role="dialog"
        aria-modal="true"
        aria-label={overlayLabel(state.overlay)}
        ref={ref}
        onKeyDown={trapDialogFocus}
      >
        {content}
      </div>
    </div>
  );
}

function ConnectionForm({
  connection,
  draft,
  onDraftChange,
  onCancel,
  onSave,
}: {
  connection: PrototypeConnection | null;
  draft?: ConnectionDraft;
  onDraftChange?(draft: ConnectionDraft): void;
  onCancel(): void;
  onSave(draft: ConnectionDraft): void;
}) {
  const [localDraft, setLocalDraft] = useState<ConnectionDraft>(
    () => draft ?? connectionDraftFrom(connection ?? undefined),
  );
  const currentDraft = draft ?? localDraft;
  const updateDraft = (next: ConnectionDraft) => {
    if (onDraftChange) onDraftChange(next);
    else setLocalDraft(next);
  };
  const handleSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const source = String(form.get("source")) as CredentialSource;
    const endpoint = String(form.get("endpoint") ?? "");
    const endpointField = event.currentTarget.elements.namedItem("endpoint");
    let transport: "https" | "http";
    try {
      const protocol = new URL(endpoint).protocol;
      if (protocol !== "https:" && protocol !== "http:") throw new Error("unsupported scheme");
      transport = protocol === "http:" ? "http" : "https";
      if (endpointField instanceof HTMLInputElement) endpointField.setCustomValidity("");
    } catch {
      if (endpointField instanceof HTMLInputElement) {
        endpointField.setCustomValidity("Use an absolute http:// or https:// endpoint.");
        endpointField.reportValidity();
      }
      return;
    }
    onSave({
      name: String(form.get("name") ?? ""),
      endpoint,
      region: String(form.get("region") ?? ""),
      transport,
      source,
      profileName: source === "sharedStaticProfile" ? String(form.get("profileName") ?? "") : undefined,
    });
  };
  return (
    <form className="cxp-form" onSubmit={handleSubmit}>
      <header><span>CONNECTION</span><h2>{connection ? "Edit access" : "Create Connection"}</h2><p>Only non-secret metadata is entered in the WebView.</p></header>
      <label>Name<input data-autofocus name="name" value={currentDraft.name} onChange={(event) => updateDraft({ ...currentDraft, name: event.target.value })} required /></label>
      <label>Endpoint<input name="endpoint" type="url" value={currentDraft.endpoint} onChange={(event) => {
        const endpoint = event.target.value;
        updateDraft({
          ...currentDraft,
          endpoint,
          transport: endpoint.startsWith("http://") ? "http" : "https",
        });
      }} required /></label>
      <div className="cxp-form__row">
        <label>Region<input name="region" value={currentDraft.region} onChange={(event) => updateDraft({ ...currentDraft, region: event.target.value })} required /></label>
        <div className="cxp-form__transport-hint"><strong>Transport policy</strong><span>The endpoint scheme is authoritative: HTTPS uses system trust; HTTP is allowed with persistent warnings.</span></div>
      </div>
      <label>Credential Source<select name="source" value={currentDraft.source} onChange={(event) => updateDraft({ ...currentDraft, source: event.target.value as CredentialSource })}><option value="keychainStatic">macOS Keychain Static</option><option value="environmentOnly">Environment Only</option><option value="sharedStaticProfile">Shared Static Profile</option><option value="anonymous">Anonymous</option></select></label>
      <label>Shared profile name <span>(used only for that Source)</span><input name="profileName" value={currentDraft.profileName ?? ""} onChange={(event) => updateDraft({ ...currentDraft, profileName: event.target.value })} /></label>
      <div className="cxp-form__note">Saving an http:// endpoint is the explicit cleartext policy. Its warning remains visible wherever this Revision is used.</div>
      <footer><button type="button" onClick={onCancel}>Cancel</button><button className="is-primary" type="submit">{connection ? "Apply new Revision" : "Continue"}</button></footer>
    </form>
  );
}

function NativeCredentialSheet({ connectionName, onBack, onSave }: { connectionName: string; onBack(): void; onSave(): void }) {
  return (
    <section className="cxp-native-sheet">
      <header><span>MACOS SECURE HANDOFF</span><h2>Credentials for “{connectionName}”</h2></header>
      <div className="cxp-native-sheet__shield" aria-hidden="true">⌘</div>
      <p>The Connections Tab remains in place while production opens the only system-owned prompt: a native AppKit Sheet for Access Key ID, Secret Key, optional Session Token, and expiry. This browser prototype intentionally renders no secret fields or fake overlay.</p>
      <dl><div><dt>WebView payload</dt><dd>Opaque intent only</dd></div><div><dt>Storage</dt><dd>WhenUnlockedThisDeviceOnly Keychain item</dd></div><div><dt>Automatic prompt</dt><dd>Never</dd></div></dl>
      <footer><button type="button" onClick={onBack}>Back to non-secret fields</button><button data-autofocus className="is-primary" type="button" onClick={onSave}>Simulate native completion</button></footer>
    </section>
  );
}

function MountRootDialog({
  state,
  connection,
  draft,
  onDraftChange,
  onCancel,
  onMount,
  onDiscovery,
}: {
  state: PrototypeState;
  connection: PrototypeConnection;
  draft?: PrototypeMountDraft;
  onDraftChange?(draft: PrototypeMountDraft): void;
  onCancel(): void;
  onMount(root: PrototypeRoot): void;
  onDiscovery(outcome: DiscoveryOutcome, page?: number): void;
}) {
  const [localDraft, setLocalDraft] = useState<PrototypeMountDraft>(() => draft ?? ({
    connectionId: connection.id,
    bucket: "",
    prefix: "",
    region: connection.region === "auto" ? "us-east-1" : connection.region,
  }));
  const currentDraft = draft ?? localDraft;
  const updateDraft = (next: PrototypeMountDraft) => {
    if (onDraftChange) onDraftChange(next);
    else setLocalDraft(next);
  };
  const handleSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    onMount({
      id: `root-prototype-${Date.now()}`,
      connectionId: connection.id,
      bucket: currentDraft.bucket,
      prefix: currentDraft.prefix,
      region: currentDraft.region,
      status: "unchecked",
      targets: [],
    });
  };
  const discovered = state.discovery.page === 2
    ? [{ bucket: "finance-archive", region: "eu-west-1" }, { bucket: "research", region: "ap-southeast-1" }]
    : [{ bucket: "analytics-prod", region: "us-east-1" }, { bucket: "shared-lake", region: "us-west-2" }];
  return (
    <form className="cxp-mount" onSubmit={handleSubmit}>
      <header><span>MOUNT OBJECT-STORE WORKSPACE ROOT</span><h2>{connection.name}</h2><p>Bucket Discovery is optional. Manual bucket, prefix, and region remain available below in every state.</p></header>
      {connection.transport === "http" ? <div className="cxp-http-warning"><strong>HTTP cleartext</strong><span>This warning cannot be dismissed for this Revision.</span></div> : null}
      <section className="cxp-discovery" aria-live="polite">
        <div className="cxp-discovery__heading"><div><strong>Bucket Discovery</strong><span>Revision {connection.revision}</span></div><button type="button" disabled={state.discovery.outcome === "loading"} onClick={() => onDiscovery("loading", 1)}>{state.discovery.outcome === "loading" ? "Listing…" : "List buckets"}</button></div>
        <DiscoveryBody outcome={state.discovery.outcome} buckets={discovered} page={state.discovery.page} hasNextPage={state.discovery.hasNextPage} onChoose={(bucket, region) => updateDraft({ ...currentDraft, bucket, region })} onNext={() => onDiscovery("loading", 2)} />
        <details className="cxp-scenarios"><summary>Prototype discovery outcomes</summary><div><button type="button" onClick={() => onDiscovery("permissionDenied")}>Permission denied</button><button type="button" onClick={() => onDiscovery("unsupported")}>Unsupported</button><button type="button" onClick={() => onDiscovery("failed")}>Failed</button><button type="button" onClick={() => onDiscovery("staleDiscarded")}>Stale result</button></div></details>
      </section>
      <fieldset><legend>Manual mount · always available</legend><label>Bucket<input data-autofocus required value={currentDraft.bucket} onChange={(event) => updateDraft({ ...currentDraft, bucket: event.target.value })} placeholder="my-bucket" /></label><label>Optional prefix<input value={currentDraft.prefix} onChange={(event) => updateDraft({ ...currentDraft, prefix: event.target.value })} placeholder="warehouse/tables" /></label><label>Bucket region<input required value={currentDraft.region} onChange={(event) => updateDraft({ ...currentDraft, region: event.target.value })} /></label></fieldset>
      <footer><button type="button" onClick={onCancel}>Cancel</button><button className="is-primary" type="submit">Mount Root</button></footer>
    </form>
  );
}

function DiscoveryBody({ outcome, buckets, page, hasNextPage, onChoose, onNext }: { outcome: DiscoveryOutcome; buckets: { bucket: string; region: string }[]; page: number; hasNextPage: boolean; onChoose(bucket: string, region: string): void; onNext(): void }) {
  if (outcome === "idle") return <p className="cxp-discovery__empty">No request yet. Saving a Connection never lists buckets.</p>;
  if (outcome === "loading") return <p className="cxp-discovery__empty" role="status">Loading one bounded page…</p>;
  if (outcome === "permissionDenied") return <p className="cxp-discovery__message is-warning"><strong>Permission denied</strong> · Manual mounting is still available.</p>;
  if (outcome === "unsupported") return <p className="cxp-discovery__message is-warning"><strong>Unsupported by this service</strong> · Enter a bucket manually.</p>;
  if (outcome === "failed") return <p className="cxp-discovery__message is-error"><strong>Discovery failed</strong> · Retry or use the manual form.</p>;
  if (outcome === "staleDiscarded") return <p className="cxp-discovery__message is-warning"><strong>Stale result discarded</strong> · The Connection Revision changed while the request was running.</p>;
  return <div className="cxp-buckets"><div className="cxp-buckets__meta">Page {page} · opaque cursor · region retained on selection</div>{buckets.map((candidate) => <button key={candidate.bucket} type="button" onClick={() => onChoose(candidate.bucket, candidate.region)}><strong>{candidate.bucket}</strong><span>{candidate.region}</span></button>)}{hasNextPage ? <button className="cxp-buckets__next" type="button" onClick={onNext}>Load next bounded page</button> : <span className="cxp-buckets__end">End of bounded results</span>}</div>;
}

function DeleteDialog({ connection, rootCount, onCancel, onDelete }: { connection: PrototypeConnection | null; rootCount: number; onCancel(): void; onDelete(): void }) {
  return <section className="cxp-delete"><header><span>DELETE CONNECTION</span><h2>{connection?.name ?? "Unavailable Connection"}</h2></header><p>Deletion durably revokes all Revisions and removes {rootCount} mounted Root specification{rootCount === 1 ? "" : "s"}. Existing Tabs and cached evidence stay visible, but later remote I/O fails revoked.</p><div className="cxp-delete__warning">Keychain cleanup may remain pending behind a non-authorizing tombstone.</div><footer><button data-autofocus type="button" onClick={onCancel}>Cancel</button><button className="is-danger" type="button" onClick={onDelete}>Delete and revoke</button></footer></section>;
}

function StateInspector({
  state,
  activeEditor,
  connectionsEditor,
  editingConnectionId,
  pendingDraft,
  returnFocusId,
  windows,
  activeWindowId,
}: {
  state: PrototypeState;
  activeEditor: ActiveEditor;
  connectionsEditor: ConnectionsEditorState;
  editingConnectionId: ConnectionId | null;
  pendingDraft: ConnectionDraft | null;
  returnFocusId: string | null;
  windows: PrototypeWindowState[];
  activeWindowId: string;
}) {
  const projection = {
    activeWindowId,
    windows: windows.map((candidate) => ({
      id: candidate.id,
      label: candidate.label,
      rootId: candidate.rootId,
      activeActivity: candidate.activeActivity,
      selectedConnectionId: candidate.selectedConnectionId,
      activeTargetId: candidate.activeTargetId,
      openTargetIds: candidate.openTargetIds,
      activeEditor: candidate.activeEditor,
      connectionsEditor: candidate.connectionsEditor,
      discovery: candidate.discovery,
      editingConnectionId: candidate.editingConnectionId,
      pendingNonSecretDraft: candidate.pendingDraft,
      returnFocusId: candidate.returnFocusId,
    })),
    activeEditor,
    connectionsEditor,
    editingConnectionId,
    pendingNonSecretDraft: pendingDraft,
    returnFocusId,
    announcement: state.announcement,
    selectedConnectionId: state.selectedConnectionId,
    selectedRootId: state.selectedRootId,
    activeTargetId: state.activeTargetId,
    openTargetIds: state.openTargetIds,
    discovery: state.discovery,
    overlay: state.overlay,
    connections: state.connections.map(({ id, revision, transport, availability, endpointState, checkState, previousRevisionCount }) => ({ id, revision, transport, availability, endpointState, checkState, previousRevisionCount })),
    roots: state.roots.map(({ id, connectionId, bucket, prefix, region, status }) => ({ id, connectionId, bucket, prefix, region, status })),
    lastEvent: state.lastEvent,
  };
  return <aside className="cxp-state" aria-label="Prototype state"><header><strong>FULL RELEVANT STATE</strong><span>Non-secret · in memory only</span></header><pre>{JSON.stringify(projection, null, 2)}</pre></aside>;
}

function commitConnection(
  draft: ConnectionDraft,
  editingId: ConnectionId | null,
  setState: Dispatch<SetStateAction<PrototypeState>>,
  createId?: ConnectionId,
) {
  setState((current) => {
    const existing = editingId ? current.connections.find((connection) => connection.id === editingId) : null;
    const id = existing?.id ?? createId ?? `connection-prototype-${Date.now()}`;
    const revisionNumber = existing ? Number(existing.revision.replace(/\D/g, "")) + 1 : 1;
    const next: PrototypeConnection = {
      id,
      revision: `cr_${String(revisionNumber).padStart(3, "0")}`,
      ...draft,
      availability: "unchecked",
      endpointState: "unchecked",
      checkState: "idle",
      previousRevisionCount: existing ? existing.previousRevisionCount + 1 : 0,
    };
    return {
      ...current,
      connections: existing ? current.connections.map((connection) => connection.id === id ? next : connection) : [...current.connections, next],
      roots: current.roots.map((root) => root.connectionId === id ? { ...root, status: "unchecked", error: undefined } : root),
      selectedConnectionId: id,
      overlay: "none",
      announcement: existing ? "Applied a new immutable Connection Revision." : "Created an unchecked Connection.",
      lastEvent: existing ? `Access edit created ${next.revision}; old Sessions remain on their prior lease.` : `Created ${id} with one opaque Credential Binding.`,
    };
  });
}

function deleteConnection(id: ConnectionId, setState: Dispatch<SetStateAction<PrototypeState>>) {
  setState((current) => {
    const connections = current.connections.filter((connection) => connection.id !== id);
    const removedRootIds = new Set(current.roots.filter((root) => root.connectionId === id).map((root) => root.id));
    const roots = current.roots.filter((root) => root.connectionId !== id);
    return {
      ...current,
      connections,
      roots,
      discovery: current.discovery.connectionId === id ? idleDiscovery() : current.discovery,
      selectedConnectionId: connections[0]?.id ?? "",
      selectedRootId: removedRootIds.has(current.selectedRootId) ? roots[0]?.id ?? "" : current.selectedRootId,
      announcement: "Connection durably deleted and all live Revisions revoked.",
      lastEvent: `Deleted ${id}; mounted discovery Roots were removed, cached Tab evidence was retained.`,
    };
  });
}

function trapDialogFocus(event: ReactKeyboardEvent<HTMLDivElement>) {
  if (event.key !== "Tab") return;
  const focusable = Array.from(event.currentTarget.querySelectorAll<HTMLElement>(
    "button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex='-1'])",
  )).filter((element) => element.offsetParent !== null);
  const first = focusable[0];
  const last = focusable.at(-1);
  if (!first || !last) {
    event.preventDefault();
    return;
  }
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault();
    first.focus();
  }
}

function statusBadge(value: CredentialAvailability | PrototypeRoot["status"]): ReactNode {
  const tone = value === "ready" ? "good" : value === "loading" || value === "unchecked" ? "neutral" : value === "locked" || value === "credentialUnavailable" ? "warning" : "danger";
  return <span className={`cxp-status is-${tone}`}>{value}</span>;
}

function statusLabel(value: PrototypeRoot["status"]) {
  return {
    unchecked: "Unchecked",
    ready: "Ready",
    loading: "Loading",
    error: "Unavailable",
    credentialUnavailable: "Credential unavailable",
  }[value];
}

function resolveStateAction<T>(next: SetStateAction<T>, current: T): T {
  return typeof next === "function"
    ? (next as (value: T) => T)(current)
    : next;
}

function createBlankWindow(id: string, label: string): PrototypeWindowState {
  return {
    id,
    label,
    rootId: null,
    activeActivity: "explorer",
    selectedConnectionId: initialState.selectedConnectionId,
    activeTargetId: null,
    openTargetIds: [],
    activeEditor: "target",
    connectionsEditor: {
      open: false,
      route: { kind: "detail", connectionId: initialState.selectedConnectionId },
    },
    discovery: idleDiscovery(),
    editingConnectionId: null,
    pendingDraft: null,
    returnFocusId: null,
  };
}

function nextWindowNumber(windows: PrototypeWindowState[]) {
  return windows.reduce((maximum, candidate) => {
    const numeric = Number(candidate.label.match(/\d+$/)?.[0] ?? 0);
    return Math.max(maximum, numeric);
  }, 0) + 1;
}

function sourceLabel(value: CredentialSource): string {
  return { keychainStatic: "Keychain Static", environmentOnly: "Environment Only", sharedStaticProfile: "Shared Static Profile", anonymous: "Anonymous" }[value];
}

function isRetryable(value: CredentialAvailability) {
  return value !== "ready" && value !== "unchecked";
}

function endpointStateLabel(value: PrototypeConnection["endpointState"]) {
  return {
    unchecked: "Unchecked — local Check sends no request",
    reachable: "Reachable in the last Root operation",
    unavailable: "Unavailable in the last Root operation",
  }[value];
}

function idleDiscovery(): PrototypeState["discovery"] {
  return {
    requestId: null,
    connectionId: null,
    revision: null,
    outcome: "idle",
    page: 0,
    hasNextPage: false,
  };
}

function defaultConnectionDraft(): ConnectionDraft {
  return {
    name: "",
    endpoint: "https://",
    region: "us-east-1",
    transport: "https",
    source: "keychainStatic",
    profileName: "default",
  };
}

function connectionDraftFrom(connection?: PrototypeConnection): ConnectionDraft {
  return connection ? {
    name: connection.name,
    endpoint: connection.endpoint,
    region: connection.region,
    transport: connection.transport,
    source: connection.source,
    profileName: connection.profileName ?? "default",
  } : defaultConnectionDraft();
}

function readVariant(): VariantKey {
  const value = new URLSearchParams(window.location.search).get("variant")?.toUpperCase();
  return value === "B" || value === "C" ? value : "A";
}

function overlayLabel(value: PrototypeState["overlay"]): string {
  return { none: "No dialog", connectionEditor: "Connection editor", nativeCredential: "Native credential Sheet", mountRoot: "Mount Root", deleteConnection: "Delete Connection" }[value];
}

function connectionName(state: PrototypeState, id: ConnectionId) { return state.connections.find((connection) => connection.id === id)?.name ?? id; }
function rootLabel(state: PrototypeState, id: RootId) { const root = state.roots.find((candidate) => candidate.id === id); return root ? rootLabelFromRoot(root) : id; }
function rootLabelFromRoot(root: PrototypeRoot) { return `s3://${root.bucket}${root.prefix ? `/${root.prefix}` : ""}`; }
function targetName(state: PrototypeState, id: string) { return state.roots.flatMap((root) => root.targets).find((target) => target.id === id)?.name ?? id; }
function discoveryAnnouncement(outcome: DiscoveryOutcome) { return { idle: "Bucket Discovery reset.", loading: "Loading one bounded bucket page.", available: "Bounded bucket candidates available.", permissionDenied: "Bucket Discovery permission denied; manual mounting remains available.", unsupported: "Bucket Discovery unsupported; manual mounting remains available.", failed: "Bucket Discovery failed; manual mounting remains available.", staleDiscarded: "Stale Bucket Discovery result discarded." }[outcome]; }
