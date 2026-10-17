import { EditorProjectionOwner } from "./performance/editorProjectionPerformance";
import type { PerformanceCaptureStateView, PerformanceEditorProjectionV1 } from "./generated/wire/types";
import type { EditorWindowScreenPoint, QueryMenuCommand } from "./generated/wire/types";
import type { WorkbenchProps } from "./types";

/**
 * The Workspace windows' native geometry and events, and the offset of a
 * dragged Tab (ADR-0125): generated from `prisena-core`'s `host_api`. The
 * offset is where inside the Tab the reader held it, and how big that Tab
 * was, in CSS pixels from its top-left corner; the drag ghost hangs from it,
 * so the shell can place a new window's first Tab exactly where the ghost was
 * released, and grow that window out of the released Tab.
 */
export type {
  EditorWindowTabOffset,
  WorkspaceWindowEvent,
  WorkspaceWindowGeometry,
} from "./generated/wire/types";
import type {
  EditorWindowTabOffset,
  WorkspaceWindowEvent,
  WorkspaceWindowGeometry,
} from "./generated/wire/types";

/** Where the reader let go of a Tab, in screen coordinates. */
export type EditorWindowPointer = EditorWindowScreenPoint;

export type ApplicationRealmEventName =
  | "format-capability-directory-changed"
  | "prisena://application-settings/changed"
  | "prisena://workbench-state/presentation-choice-changed";
const APPLICATION_REALM_EVENTS: ReadonlySet<string> = new Set<ApplicationRealmEventName>([
  "format-capability-directory-changed",
  "prisena://application-settings/changed",
  "prisena://workbench-state/presentation-choice-changed",
]);
const MAX_APPLICATION_LISTENERS_PER_EDITOR = 6;

export type PerformanceCaptureEventName = "prisena://performance-capture/changed" | "prisena://performance-capture/flush";

/** Native Window identity and control, separate from Workspace/Tab ownership. */
export interface WorkspaceWindowPlatform {
  ownerLabel: string;
  performanceState?(): PerformanceCaptureStateView;
  listenApplicationEvent?(name: ApplicationRealmEventName, receive: (payload: unknown) => void): Promise<() => void>;
  listenPerformance?(label: string, name: PerformanceCaptureEventName, receive: (payload: unknown) => void): Promise<() => void>;
  read(): Promise<WorkspaceWindowGeometry>;
  focus(nativeLabel: string, focusRequestId?: string): Promise<boolean>;
  close(nativeLabel: string): Promise<unknown>;
  present(
    nativeLabel: string,
    screenPoint?: EditorWindowPointer,
    tabOffset?: EditorWindowTabOffset,
  ): Promise<boolean>;
  listen(receive: (event: WorkspaceWindowEvent) => void): Promise<() => void>;
}
const HOST_KEY = "__prisenaEditorWindows";
const HASH_PREFIX = "#editor-window=";
/**
 * Where a torn-off window opens relative to the pointer: far enough left and
 * up that the dragged Tab lands under the cursor in the new window's strip
 * rather than beside it. The host owns this because only the host knows what
 * the new window's chrome looks like.
 */
const TEAR_OFF_OFFSET = { x: 80, y: 80 };
/** Placement for a window opened without a pointer, e.g. from a Tab's menu. */
const CASCADE_OFFSET = 80;
/**
 * Upstream marks `code/auxiliaryWindow/willOpen`/`didOpen` around the same
 * moment. These are silent: nothing reads them but the Web Inspector, or
 * `performance.getEntriesByType("measure")` in the owner's realm (ADR-0125).
 */
const MARK_PREFIX = "prisena/editorWindow/";
type EditorWindowMark =
  | "dragend" | "geometry" | "detached" | "presentRequested" | "presented" | "rendered";

export function editorWindowId(hash: string = window.location.hash): string | null {
  if (!hash.startsWith(HASH_PREFIX)) return null;
  const [id, placement, ...rest] = hash.slice(HASH_PREFIX.length).split("&");
  if (!/^editor-[0-9]+$/.test(id) || rest.length > 0) return null;
  if (placement === undefined || placement === "at-pointer" || placement === "warm") return id;
  if (!placement.startsWith("at-pointer=")) return null;
  const coordinates = placement.slice("at-pointer=".length).split(",");
  return coordinates.length === 2 && coordinates.every((value) =>
    /^-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?$/.test(value) && Number.isFinite(Number(value))) ? id : null;
}

interface EditorWindowAssignment {
  tabId: string;
  sourcePlacement: string | undefined;
  destinationPlacement?: string;
  pointer?: EditorWindowPointer;
  /** Retained beside the release point; the shell needs both to place the Tab. */
  grab?: EditorWindowTabOffset;
  applied: boolean;
}

interface EditorWindowEntry {
  id: string;
  diagnosticConnection?: number;
  window: Window;
  assignment: EditorWindowAssignment | null;
  connected: boolean;
  /** The window has been ordered front. Its Tab may not have arrived yet. */
  presented: boolean;
  presenting: boolean;
  /** The child acknowledged the committed Tab's first layout in this window. */
  rendered: boolean;
  /** Raised once when this window becomes visible, so the child can explain a wait. */
  onPresented: (() => void) | null;
  snapshot: WorkbenchProps | null;
  listener: ((snapshot: WorkbenchProps | null, diagnostic?: PerformanceEditorProjectionV1) => void) | null;
  timeout: number;
  /** Removed with the entry, so a closed child cannot keep claiming focus. */
  focused: (() => void) | null;
  /**
   * The child's own native window label, as the child reported it when it
   * connected. `null` wherever there is no shell, e.g. the Browser Mock.
   */
  nativeLabel: string | null;
  performanceListeners: Set<() => void>;
  applicationListeners: Set<() => void>;
  focusSqlEditor: ((documentId: string) => void) | null;
  /** The child's own Query input, which decides a native Query menu command (#658 D3). */
  queryMenuCommand: ((command: QueryMenuCommand) => void) | null;
  whenSettled: Promise<void>;
  settle(): void;
  retryClose?: () => Promise<boolean>;
}

/** The outer screen rectangle a window occupies, including its native chrome. */
interface WindowRect {
  screenX: number;
  screenY: number;
  outerWidth: number;
  outerHeight: number;
}

function pointerIsInsideWindow(
  rect: WindowRect, pointer: EditorWindowPointer,
): boolean {
  return pointer.screenX >= rect.screenX
    && pointer.screenX <= rect.screenX + rect.outerWidth
    && pointer.screenY >= rect.screenY
    && pointer.screenY <= rect.screenY + rect.outerHeight;
}

export interface EditorWindowHost {
  listenApplicationEvent(id: string, child: Window, name: ApplicationRealmEventName, receive: (payload: unknown) => void): Promise<() => void>;
  listenPerformance(id: string, child: Window, name: PerformanceCaptureEventName, receive: (payload: unknown) => void): Promise<() => void>;
  connect(
    id: string,
    child: Window,
    receive: (props: WorkbenchProps | null, diagnostic?: PerformanceEditorProjectionV1) => void,
    /**
     * What the child knows about itself that the owner cannot see: its native
     * window label, so an action run in the owner's realm can still name the
     * window that asked for it (ADR-0121); and what only the owner knows about
     * the child: that its window is now on screen, so a wait in a window
     * nobody can see is never explained (ADR-0125).
     */
    options?: {
      nativeLabel?: string | null; onPresented?(): void; onPerformanceState?(state: PerformanceCaptureStateView): void;
      focusSqlEditor?(documentId: string): void; queryMenuCommand?(command: QueryMenuCommand): void;
    },
  ): () => void;
  /** Consume the owner's pending undo baseline in the editor's own realm. */
  takePriorSqlDraft?(id: string, child: Window, documentId: string): string | undefined;
  /**
   * The child's window is going away without the owner having asked: the
   * reader closed it. Its Tabs close with it (ADR-0172).
   */
  windowClosing(id: string, child: Window): void;
  /**
   * The Tab's first content commit, not a hidden-window animation frame. The
   * window is already on screen by then; this only acknowledges that what it
   * was opened for arrived, and stops the watchdog that would take it away.
   */
  didRender(id: string, child: Window, snapshot: WorkbenchProps): void;
  didCommitProjection(id: string, child: Window, snapshot: WorkbenchProps, diagnostic: PerformanceEditorProjectionV1): void;
  /**
   * The Tool Dock layout the owner requests now (ADR-0173), which the child's
   * Workbench starts from. A warm window is prepared long before a Tab is torn
   * off into it, so what its own realm read then may be stale. `null` when the
   * owner has none to offer.
   */
  workbenchLayout?(id: string, child: Window): unknown;
}

type OwnerWindow = Window & { [HOST_KEY]?: EditorWindowHost };

export function parentEditorWindowHost(documentWindow: Window = window): EditorWindowHost | null {
  try { return (documentWindow.opener as OwnerWindow | null)?.[HOST_KEY] ?? null; }
  catch { return null; }
}

/** The opener retains all evidence and actions. Children mount their own UI
 * realm so focus, menus, CodeMirror and drag sensors use their own document. */
export function createEditorWindowHost({
  detach, restore, closeTabs, moveTab, focus, reportError, nativeWindows, source, workbenchLayout,
  takePriorSqlDraft, performance = globalThis.performance,
}: {
  detach(tabId: string, windowId: string): boolean;
  /** Return every Tab of a window the owner is taking away, to the main window. */
  restore(windowId: string): void;
  /**
   * The reader closed this window: close its Tabs as their Close would, and
   * return to the main window only those that cannot close now (ADR-0172).
   */
  closeTabs(windowId: string): void;
  moveTab(tabId: string, windowId: string | null): void;
  focus(windowId: string | null): void;
  reportError(): void;
  nativeWindows?: WorkspaceWindowPlatform;
  /** A movable Tab's current Pane, or null after close/revocation. */
  source?(tabId: string): string | null;
  /** The owner's requested Tool Dock layout, which a child's Workbench starts from. */
  workbenchLayout?(): unknown;
  takePriorSqlDraft?(documentId: string): string | undefined;
  /** The owner realm's timeline. Injected so a test can read the sequence. */
  performance?: Pick<Performance, "mark" | "measure">;
}, owner: Window = window) {
  const entries = new Map<string, EditorWindowEntry>();
  let sequence = 0;
  let stopping = false;
  let poll: number | undefined;
  let idlePreparation: number | undefined;
  let staging: EditorWindowEntry | null = null;
  const resolving = new Map<string, symbol>();
  let lifetime = 0;
  let publication = 0;
  let focusRequest = 0;
  let browserNavigationFocusDepth = 0;
  let nativeReady: Promise<void> | undefined;
  let unlistenNative: (() => void) | undefined;
  let focusedNativeLabel = nativeWindows?.ownerLabel;
  let stopWaiting = () => {};
  let stopped = new Promise<void>((resolve) => { stopWaiting = resolve; });
  const ownerFocused = () => { if (browserNavigationFocusDepth === 0) focus(null); };
  let previousMark: EditorWindowMark | null = null;
  /**
   * One linear chain per request, so each step is measured against the step
   * that actually preceded it rather than against a fixed predecessor a
   * Browser Mock or a menu request never records.
   */
  const mark = (name: EditorWindowMark) => {
    if (typeof performance?.mark !== "function") return;
    const from = previousMark;
    previousMark = name;
    performance.mark(`${MARK_PREFIX}${name}`);
    if (from === null || typeof performance.measure !== "function") return;
    try { performance.measure(`${MARK_PREFIX}${from}→${name}`, `${MARK_PREFIX}${from}`, `${MARK_PREFIX}${name}`); }
    catch { /* a discarded start mark is not worth an error banner */ }
  };

  const nativeFocus = (label: string | undefined) => {
    if (!label || stopping) return false;
    if (label === nativeWindows?.ownerLabel) { focus(null); return true; }
    const target = [...entries].find(([, entry]) => entry.presented && entry.nativeLabel === label);
    if (!target) return false;
    focus(target[0]);
    return true;
  };
  const focusPresentation = (id: string | null) => {
    const entry = id === null ? null : entries.get(id);
    if (nativeWindows && entry && !entry.presented) return;
    const label = id === null ? nativeWindows?.ownerLabel : entry?.nativeLabel;
    if (nativeWindows && label) {
      const requestedInLifetime = lifetime;
      void nativeWindows.focus(label).catch(() => {
        if (!stopping && requestedInLifetime === lifetime) reportError();
      });
    } else (id === null ? owner : entry?.window)?.focus();
  };
  const releaseStage = (entry: EditorWindowEntry) => {
    if (staging === entry) staging = null;
    entry.settle();
  };
  /**
   * Release a window. `outcome` says what becomes of its Tabs: `return` sends
   * them to the main window (an explicit return, a window that never filled,
   * the owner going away), `close` closes them because the reader closed the
   * window (ADR-0172), and `keep` leaves them where the reducer has them.
   */
  const close = (id: string, outcome: "return" | "close" | "keep", closePresentation = true) => {
    const entry = entries.get(id);
    if (!entry) return;
    entries.delete(id);
    diagnostic.cancel(entry);
    owner.clearTimeout(entry.timeout);
    if (entry.focused) entry.window.removeEventListener("focus", entry.focused);
    const tabIds = snapshotTabIds(entry.snapshot);
    // A window can now be on screen before its Tab has arrived, so what frees
    // the request is the acknowledged content, not the reveal.
    if (entry.assignment && (!entry.rendered || !entry.snapshot)) tabIds.add(entry.assignment.tabId);
    for (const tabId of tabIds) resolving.delete(tabId);
    for (const unlisten of entry.performanceListeners) { try { unlisten(); } catch { /* diagnostic only */ } }
    entry.performanceListeners.clear();
    for (const unlisten of entry.applicationListeners) unlisten();
    entry.applicationListeners.clear();
    entry.snapshot = null;
    entry.listener?.(null);
    entry.listener = null;
    entry.focusSqlEditor = null;
    entry.queryMenuCommand = null;
    if (entry.assignment?.applied) {
      if (outcome === "return") restore(id);
      else if (outcome === "close") closeTabs(id);
    }
    if (!closePresentation) { releaseStage(entry); return; }
    if (nativeWindows && entry.nativeLabel) {
      const requestedInLifetime = lifetime;
      let closing: Promise<boolean> | undefined;
      const label = entry.nativeLabel;
      // A refused native close must not orphan the one hidden slot. Keep a
      // retryable cleanup handle until native close or destruction confirms it.
      entry.retryClose = () => closing ??= nativeWindows.close(label).then(() => {
        releaseStage(entry);
        return true;
      }).catch(() => {
        if (!stopping && requestedInLifetime === lifetime) reportError();
        return false;
      }).finally(() => { closing = undefined; });
      void entry.retryClose();
      // Wake requests waiting for presentation so they can join this cleanup
      // attempt. Capacity stays occupied until native close actually succeeds.
      entry.settle();
    } else {
      if (!entry.window.closed) entry.window.close();
      releaseStage(entry);
    }
  };
  /**
   * A window that was revealed but never received its Tab is taken away again,
   * which is why the reveal does not stop this clock (ADR-0125).
   */
  const watch = (entry: EditorWindowEntry) => {
    owner.clearTimeout(entry.timeout);
    entry.timeout = owner.setTimeout(() => {
      if (entries.get(entry.id) !== entry || entry.rendered) return;
      const requested = entry.assignment !== null;
      close(entry.id, "return");
      if (requested && !stopping) {
        reportError();
        // A revealed window that never filled is gone; keep a warm one ready.
        prepareWhenIdle();
      }
    }, 15000);
  };
  const announcePresented = (entry: EditorWindowEntry) => {
    const announce = entry.onPresented;
    entry.onPresented = null;
    announce?.();
  };
  /**
   * Order the window front as soon as the Tab has left its source, and let the
   * owner's render, the publication and the child's own render fill it
   * afterwards. Upstream opens its auxiliary window first for the same reason:
   * a hidden WKWebView paints nothing, so waiting for content is waiting for
   * every one of those steps before the first pixel exists (ADR-0125).
   */
  const present = (entry: EditorWindowEntry) => {
    const assignment = entry.assignment;
    if (!nativeWindows || !entry.nativeLabel || !assignment?.applied
      || entry.presented || entry.presenting || stopping) return;
    entry.presenting = true;
    mark("presentRequested");
    const presentedInLifetime = lifetime;
    void nativeWindows.present(entry.nativeLabel, assignment.pointer, assignment.grab).then((shown) => {
      if (stopping || lifetime !== presentedInLifetime || entries.get(entry.id) !== entry) return;
      if (!shown || (source && source(assignment.tabId) !== assignment.destinationPlacement)) {
        close(entry.id, "return");
        if (!shown) reportError();
        return;
      }
      entry.presented = true;
      entry.presenting = false;
      mark("presented");
      announcePresented(entry);
      releaseStage(entry);
      nativeFocus(focusedNativeLabel);
      // The next warm document is not prepared yet: the owner and its
      // children share one WebContent process, so loading another bundle now
      // would compete with the render that is about to fill this window.
    }).catch(() => {
      if (stopping || lifetime !== presentedInLifetime || entries.get(entry.id) !== entry) return;
      close(entry.id, "return");
      reportError();
    });
  };
  const assign = (entry: EditorWindowEntry): boolean => {
    const assignment = entry.assignment;
    if (!entry.connected || !assignment || assignment.applied) return false;
    if ((source && source(assignment.tabId) !== assignment.sourcePlacement)
      || !detach(assignment.tabId, entry.id)) {
      close(entry.id, "keep");
      return false;
    }
    assignment.applied = true;
    assignment.destinationPlacement = source?.(assignment.tabId) ?? undefined;
    mark("detached");
    if (nativeWindows) {
      // The hidden destination must not claim the active Window before show.
      nativeFocus(focusedNativeLabel);
      present(entry);
    } else {
      // The Browser Mock's popup has been visible since `open`.
      entry.presented = true;
      owner.clearTimeout(entry.timeout);
      announcePresented(entry);
      entry.focused = () => { if (browserNavigationFocusDepth === 0) focus(entry.id); };
      entry.window.addEventListener("focus", entry.focused);
      entry.focused();
    }
    return true;
  };
  const create = (assignment: EditorWindowAssignment | null): EditorWindowEntry | null => {
    owner.clearTimeout(idlePreparation);
    idlePreparation = undefined;
    const id = `editor-${++sequence}`;
    const url = new URL(owner.location.href);
    const pointer = assignment?.pointer;
    url.hash = `${HASH_PREFIX}${id}${nativeWindows ? "&warm" : pointer ? `&at-pointer=${pointer.screenX},${pointer.screenY}` : ""}`;
    const x = Math.round(pointer ? pointer.screenX - TEAR_OFF_OFFSET.x : owner.screenX + CASCADE_OFFSET);
    const y = Math.round(pointer ? pointer.screenY - TEAR_OFF_OFFSET.y : owner.screenY + CASCADE_OFFSET);
    const child = owner.open(url.href, "_blank", `popup,width=1080,height=700,left=${x},top=${y}`);
    if (!child) return null;
    let settle = () => {};
    const whenSettled = new Promise<void>((resolve) => { settle = resolve; });
    const entry: EditorWindowEntry = {
      id, window: child, assignment, connected: false, presented: false, presenting: false,
      rendered: false, onPresented: null, snapshot: null, listener: null, timeout: 0,
      focused: null, nativeLabel: null, performanceListeners: new Set(), applicationListeners: new Set(),
      focusSqlEditor: null, queryMenuCommand: null, whenSettled, settle,
    };
    entries.set(id, entry);
    if (nativeWindows) staging = entry;
    watch(entry);
    return entry;
  };
  const prepare = () => {
    if (!nativeWindows || stopping || (staging && entries.has(staging.id))) return;
    const preparedInLifetime = lifetime;
    void (nativeReady ?? Promise.resolve()).then(async () => {
      if (staging?.retryClose && !await staging.retryClose()) return;
      if (stopping || lifetime !== preparedInLifetime || staging) return;
      // Automatic preparation is one best effort. It neither binds data nor
      // produces an error banner or a repeating retry loop if it cannot start.
      try { create(null); } catch { /* a later explicit move can retry */ }
    }).catch(() => undefined);
  };
  const prepareWhenIdle = () => {
    if (!nativeWindows || stopping || idlePreparation !== undefined) return;
    idlePreparation = owner.setTimeout(() => {
      idlePreparation = undefined;
      prepare();
    }, 100);
  };
  const diagnostic = new EditorProjectionOwner({ timer: (run,delay) => owner.setTimeout(run,delay), cancel: handle => owner.clearTimeout(handle) });
  const sendProjection = (entry: EditorWindowEntry, snapshot: WorkbenchProps, build = diagnostic.begin(entry.diagnosticConnection ?? 0)) => {
    if (entry.listener) diagnostic.send(entry,snapshot,build,token => entry.listener?.(snapshot,token));
  };
  const host: EditorWindowHost = {
    async listenApplicationEvent(id, child, name, receive) {
      const entry = entries.get(id);
      // Bootstrap precedes projection connect. The retained popup identity is
      // already authenticated, and these application events carry no secrets.
      if (!APPLICATION_REALM_EVENTS.has(name)
        || !entry || entry.window !== child || child.closed || stopping || !nativeWindows?.listenApplicationEvent
        || entry.applicationListeners.size >= MAX_APPLICATION_LISTENERS_PER_EDITOR) throw new Error("applicationEventUnavailable");
      let disposed = false;
      let nativeUnlisten: (() => void) | undefined;
      let teardownRequested = false;
      const releaseNative = () => {
        if (!nativeUnlisten || teardownRequested) return;
        teardownRequested = true;
        void Promise.resolve().then(() => nativeUnlisten?.()).catch(reportError);
      };
      const unsubscribe = () => {
        if (disposed) return;
        disposed = true;
        entry.applicationListeners.delete(unsubscribe);
        // Cleanup failures use the existing window error surface; never hide them.
        releaseNative();
      };
      entry.applicationListeners.add(unsubscribe);
      try {
        nativeUnlisten = await nativeWindows.listenApplicationEvent(name, payload => {
          if (!disposed && !stopping && entries.get(id) === entry && !child.closed) receive(payload);
        });
        if (disposed || stopping || entries.get(id) !== entry || child.closed) {
          unsubscribe();
          releaseNative();
        }
        return unsubscribe;
      } catch (error) {
        unsubscribe();
        throw error;
      }
    },
    async listenPerformance(id, child, name, receive) {
      const entry = entries.get(id);
      if ((name !== "prisena://performance-capture/changed" && name !== "prisena://performance-capture/flush") || !entry || entry.window !== child || !entry.connected || !entry.nativeLabel || !entry.listener
        || stopping || !nativeWindows?.listenPerformance || entry.performanceListeners.size >= 2) throw new Error("performanceCaptureUnavailable");
      const connection = entry.listener;
      let disposed = false;
      let nativeUnlisten: (() => void) | undefined;
      const unsubscribe = () => { if (disposed) return; disposed = true; entry.performanceListeners.delete(unsubscribe); try { void Promise.resolve(nativeUnlisten?.()).catch(() => undefined); } catch { /* diagnostic only */ } };
      entry.performanceListeners.add(unsubscribe);
      try {
        nativeUnlisten = await nativeWindows.listenPerformance(entry.nativeLabel, name, payload => {
          if (!disposed && !stopping && entries.get(id) === entry && entry.listener === connection) {
            try { receive(payload); } catch { /* diagnostic only */ }
          }
        });
        if (disposed || stopping || entries.get(id) !== entry || entry.listener !== connection) { void Promise.resolve(nativeUnlisten()).catch(() => undefined); unsubscribe(); }
        return unsubscribe;
      } catch (error) { unsubscribe(); throw error; }
    },
    connect(id, child, receive, options) {
      const entry = entries.get(id);
      if (!entry || entry.window !== child || stopping) throw new Error("Unknown editor window");
      entry.diagnosticConnection = diagnostic.connection(entry);
      entry.nativeLabel = options?.nativeLabel ?? null;
      entry.onPresented = options?.onPresented ?? null;
      entry.focusSqlEditor = options?.focusSqlEditor ?? null;
      entry.queryMenuCommand = options?.queryMenuCommand ?? null;
      const shownBefore = entry.presented;
      for (const unlisten of entry.performanceListeners) { try { unlisten(); } catch { /* diagnostic only */ } }
      entry.performanceListeners.clear();
      entry.listener = receive;
      if (!entry.connected) {
        entry.connected = true;
        if (entry.assignment) {
          if (!assign(entry)) {
            if (!nativeWindows) throw new Error("The Tab is no longer available");
            return () => {};
          }
        } else owner.clearTimeout(entry.timeout);
      }
      // Seed the authenticated child's diagnostic gate before the retained first
      // projection. This cached fact never delays delivery or changes its authority.
      if (entry.nativeLabel && nativeWindows?.performanceState && options?.onPerformanceState) {
        try { options.onPerformanceState(nativeWindows.performanceState()); } catch { /* diagnostic only */ }
      }
      // A child that reconnects into a window already on screen learns at once;
      // one connecting into a warm window learns when `present` resolves.
      if (shownBefore) announcePresented(entry);
      if (entry.snapshot) sendProjection(entry,entry.snapshot);
      return () => {
        if (entry.listener !== receive) return;
        diagnostic.cancel(entry);
        entry.listener = null;
        entry.focusSqlEditor = null;
        entry.queryMenuCommand = null;
        for (const unlisten of entry.performanceListeners) { try { unlisten(); } catch { /* diagnostic only */ } }
        entry.performanceListeners.clear();
      };
    },
    didCommitProjection(id, child, snapshot, token) {
      const entry = entries.get(id);
      if (entry && entry.window === child && entry.snapshot === snapshot && !stopping) diagnostic.committed(entry,snapshot,token);
    },
    didRender(id, child, snapshot) {
      const entry = entries.get(id);
      const assignment = entry?.assignment;
      if (!entry || entry.window !== child || !assignment?.applied || entry.snapshot !== snapshot
        || entry.rendered || (source && source(assignment.tabId) !== assignment.destinationPlacement)
        || !snapshotTabIds(snapshot).has(assignment.tabId) || stopping) return;
      entry.rendered = true;
      owner.clearTimeout(entry.timeout);
      mark("rendered");
      // The Tab is on screen; the JS thread is free for the next warm document.
      prepareWhenIdle();
    },
    windowClosing(id, child) {
      // Only a window the owner did not take away is still registered here;
      // the owner's own closes have already released it.
      if (entries.get(id)?.window === child) close(id, stopping ? "keep" : "close");
    },
    workbenchLayout(id, child) {
      const entry = entries.get(id);
      if (!entry || entry.window !== child || child.closed || stopping) return null;
      return workbenchLayout?.() ?? null;
    },
    takePriorSqlDraft(id, child, documentId) {
      const entry = entries.get(id);
      if (!entry || entry.window !== child || child.closed || !entry.listener || stopping
        || !entry.snapshot?.panes.some((pane) => pane.tabs.some((tab) => tab.kind === "file" && tab.sessionId === documentId))) return undefined;
      return takePriorSqlDraft?.(documentId);
    },
  };
  const stop = () => {
    stopping = true;
    lifetime++;
    stopWaiting();
    resolving.clear();
    owner.clearTimeout(idlePreparation);
    idlePreparation = undefined;
    unlistenNative?.();
    unlistenNative = undefined;
    owner.clearInterval(poll);
    for (const id of entries.keys()) close(id, "return");
    if (staging?.retryClose) void staging.retryClose();
    if ((owner as OwnerWindow)[HOST_KEY] === host) delete (owner as OwnerWindow)[HOST_KEY];
    owner.removeEventListener("beforeunload", stop);
    owner.removeEventListener("focus", ownerFocused);
  };
  const windowAt = (pointer: EditorWindowPointer): string | null | undefined => {
    for (const [id, entry] of entries) {
      if (entry.presented && !entry.window.closed && pointerIsInsideWindow(entry.window, pointer)) return id;
    }
    return pointerIsInsideWindow(owner, pointer) ? null : undefined;
  };
  const openAt = async (
    tabId: string, pointer?: EditorWindowPointer, atNativePointer = false, grab?: EditorWindowTabOffset,
  ): Promise<void> => {
    if (atNativePointer && !nativeWindows) return;
    const sourcePlacement = source?.(tabId);
    if (stopping || sourcePlacement === null || resolving.has(tabId)) return;
    const existing = [...entries].find(([, entry]) => !entry.presented && entry.assignment?.tabId === tabId);
    if (existing) return;
    const openedInLifetime = lifetime;
    const request = Symbol();
    resolving.set(tabId, request);
    const stillAdmitted = () => !stopping && lifetime === openedInLifetime
      && resolving.get(tabId) === request && source?.(tabId) === sourcePlacement;
    try {
      if (nativeReady) await nativeReady;
      if (!stillAdmitted()) return;
      if (pointer || atNativePointer) {
        let target: string | null | undefined;
        if (nativeWindows) {
          const geometry = await nativeWindows.read();
          mark("geometry");
          if (!stillAdmitted()) return;
          if (geometry.ownerNativeLabel !== nativeWindows.ownerLabel) { reportError(); return; }
          if (geometry.pointer.primaryButtonDown) return;
          pointer = geometry.pointer;
          for (const rect of geometry.windows) {
            if (!pointerIsInsideWindow(rect, pointer)) continue;
            if (rect.nativeLabel === nativeWindows.ownerLabel) { target = null; break; }
            const hit = [...entries].find(([, entry]) => entry.presented
              && !entry.window.closed && entry.nativeLabel === rect.nativeLabel);
            if (hit) { target = hit[0]; break; }
          }
        } else if (pointer) target = windowAt(pointer);
        if (target !== undefined) {
          moveTab(tabId, target);
          focusPresentation(target);
          return;
        }
      }
      // Existing-window moves never wait for preparation. For a new Window,
      // retain the release point while the single staging slot is occupied.
      while (nativeWindows && staging && (staging.assignment || !entries.has(staging.id))) {
        if (!entries.has(staging.id) && staging.retryClose) {
          if (!await staging.retryClose()) return;
        } else await Promise.race([staging.whenSettled, stopped]);
        if (!stillAdmitted()) return;
      }
      if (!stillAdmitted()) return;
      const assignment: EditorWindowAssignment = { tabId, sourcePlacement, pointer, grab, applied: false };
      const entry = nativeWindows && staging ? staging : create(assignment);
      if (!entry) { reportError(); return; }
      entry.assignment = assignment;
      watch(entry);
      // The detach and the reveal are one step. A window admitted for a Tab
      // that has not connected yet is revealed when it does (ADR-0125).
      if (entry.connected) assign(entry);
    } catch { if (stillAdmitted()) reportError(); }
    finally { if (resolving.get(tabId) === request) resolving.delete(tabId); }
  };
  return {
    start() {
      if (stopping) stopped = new Promise<void>((resolve) => { stopWaiting = resolve; });
      stopping = false;
      focusedNativeLabel = nativeWindows?.ownerLabel;
      (owner as OwnerWindow)[HOST_KEY] = host;
      owner.addEventListener("beforeunload", stop);
      if (nativeWindows) {
        const startedInLifetime = lifetime;
        nativeReady = nativeWindows.listen((event) => {
          if (stopping || startedInLifetime !== lifetime) return;
          const target = [...entries].find(([, entry]) => entry.nativeLabel === event.nativeLabel);
          if (event.kind === "focused") {
            // Native captures this source at the OS notification, before IPC
            // can delay it. Replay commits through its guarded promise; its
            // event is never a user visit after commit, cancellation or loss.
            if (event.focusRequestId != null) return;
            if (event.nativeLabel !== nativeWindows.ownerLabel && !target?.[1].presented && !target?.[1].presenting) return;
            focusedNativeLabel = event.nativeLabel;
            nativeFocus(event.nativeLabel);
          } else if (target) close(target[0], "close", false);
          else if (staging?.nativeLabel === event.nativeLabel) releaseStage(staging);
        }).then((unlisten) => {
          if (stopping || startedInLifetime !== lifetime) unlisten();
          else unlistenNative = unlisten;
        });
        void nativeReady.catch(() => { if (!stopping && startedInLifetime === lifetime) reportError(); });
        prepareWhenIdle();
      } else owner.addEventListener("focus", ownerFocused);
      poll = owner.setInterval(() => {
        for (const [id, entry] of entries) if (entry.window.closed) close(id, "close", false);
        if (staging?.window.closed) releaseStage(staging);
      }, 500);
      return stop;
    },
    prepare,
    open(tabId: string, pointer?: EditorWindowPointer) {
      previousMark = null;
      return openAt(tabId, pointer);
    },
    moveAtPointer(tabId: string, grab?: EditorWindowTabOffset) {
      // The owner's realm, and the first thing that happens after WebKit
      // finally delivers `dragend`: everything measured here follows it.
      previousMark = null;
      mark("dragend");
      return openAt(tabId, undefined, true, grab);
    },
    nativeLabel(id: string): string | null { return entries.get(id)?.nativeLabel ?? null; },
    focusSqlEditor(id: string, documentId: string): void {
      const entry = entries.get(id);
      if (!entry || !entry.listener || !entry.presented || entry.window.closed || stopping) return;
      entry.focusSqlEditor?.(documentId);
    },
    /**
     * Give a native Query menu command to the presented Editor Window the shell
     * found frontmost (#658 D3), whose own Query input decides it against its
     * active Tab. `false` when no connected window has that native label.
     */
    queryMenuCommand(nativeLabel: string, command: QueryMenuCommand): boolean {
      if (stopping) return false;
      const entry = [...entries.values()].find((candidate) => candidate.nativeLabel === nativeLabel);
      if (!entry?.listener || !entry.queryMenuCommand || !entry.presented || entry.window.closed) return false;
      entry.queryMenuCommand(command);
      return true;
    },
    activate: nativeFocus,
    /**
     * Focus an already-presented Workspace window for navigation. The request
     * id marks native notifications, while the caller's intent controls whether
     * the acknowledged presentation may commit. No timer or guessed event
     * attribution can swallow a subsequent real user focus.
     */
    async focusWindow(id: string | null, isCurrent: () => boolean): Promise<boolean> {
      const requestedInLifetime = lifetime;
      const request = ++focusRequest;
      const entry = id === null ? null : entries.get(id);
      const listener = entry?.listener;
      const target = id === null ? owner : entry?.window;
      const label = id === null ? nativeWindows?.ownerLabel : entry?.nativeLabel;
      const current = () => !stopping && lifetime === requestedInLifetime
        && focusRequest === request && isCurrent() && target !== undefined && !target.closed
        && (id === null || (entry !== undefined && entries.get(id) === entry
          && entry.connected && entry.presented && listener != null && entry.listener === listener
          && entry.nativeLabel === label));
      try {
        if (!target || !current()) return false;
        if (nativeWindows) {
          if (!label) return false;
          if (nativeReady) await nativeReady;
          if (!current()) return false;
          // getRandomValues works on the native custom-scheme origin too.
          // Correlation only, not authority; below the native 64-ASCII bound.
          const focusRequestId = "navfocus-" + Array.from(crypto.getRandomValues(new Uint32Array(4)),
            word => word.toString(16).padStart(8, "0")).join("");
          if (!await nativeWindows.focus(label, focusRequestId)) return false;
          // A later tear-off uses the last admitted focus, never a stale tagged
          // notification. No owner navigation is dispatched before commit.
          if (current()) focusedNativeLabel = label;
        } else {
          // Browser focus is best effort. Its synchronous DOM notification is
          // not a second owner transition before the controller commits.
          browserNavigationFocusDepth++;
          try { target.focus(); } finally { browserNavigationFocusDepth--; }
        }
        return current();
      } catch {
        return false;
      }
    },
    move(tabId: string, windowId: string | null) {
      if (stopping || source?.(tabId) === null) return;
      if (windowId !== null && !entries.get(windowId)?.presented) return;
      resolving.delete(tabId);
      moveTab(tabId, windowId);
      focusPresentation(windowId);
    },
    publish(project: (id: string) => WorkbenchProps | null) {
      const currentPublication = ++publication;
      const changes: Array<{ entry: EditorWindowEntry; snapshot: WorkbenchProps | null; withdrawal: boolean; build: ReturnType<EditorProjectionOwner["begin"]> }> = [];
      for (const entry of entries.values()) {
        if (!entry.assignment?.applied) continue;
        const build = diagnostic.begin(entry.diagnosticConnection ?? 0);
        let snapshot: WorkbenchProps | null;
        try { snapshot = project(entry.id); } finally { diagnostic.built(build); }
        if (publication !== currentPublication) return;
        const next = snapshot && snapshot.panes.some((pane) => pane.tabs.length > 0) ? snapshot : null;
        if (next && sameWorkbenchSnapshot(entry.snapshot, next)) continue;
        const nextIds = snapshotTabIds(next);
        const withdrawal = !next || [...snapshotTabIds(entry.snapshot)].some((id) => !nextIds.has(id));
        changes.push({ entry, snapshot: next, withdrawal, build });
      }
      // Retire every source first. Source listeners synchronously withdraw
      // removed Tabs before another realm can commit a target and show it.
      for (const { entry, snapshot, build } of changes.filter((change) => change.withdrawal)) {
        if (publication !== currentPublication) return;
        if (entries.get(entry.id) !== entry) continue;
        if (!snapshot) close(entry.id, "return");
        else { entry.snapshot = snapshot; sendProjection(entry,snapshot,build); }
      }
      for (const { entry, snapshot, withdrawal, build } of changes) {
        if (publication !== currentPublication) return;
        if (withdrawal || !snapshot || entries.get(entry.id) !== entry) continue;
        entry.snapshot = snapshot;
        sendProjection(entry,snapshot,build);
      }
    },
    returnWindow(id: string) {
      if (stopping || !entries.has(id)) return;
      const hadTab = entries.get(id)?.assignment?.applied;
      close(id, "return");
      if (hadTab) focusPresentation(null);
    },
  };
}

function snapshotTabIds(snapshot: WorkbenchProps | null): Set<string> {
  return new Set(snapshot?.panes.flatMap((pane) => pane.tabs.map((tab) => tab.tabId)) ?? []);
}

/** Shallow, because every field is either a value or a memoised projection. */
function sameWorkbenchSnapshot(
  previous: WorkbenchProps | null, next: WorkbenchProps,
): boolean {
  if (!previous) return false;
  const keys = Object.keys(next) as Array<keyof WorkbenchProps>;
  return keys.length === Object.keys(previous).length
    && keys.every((key) => previous[key] === next[key]);
}
