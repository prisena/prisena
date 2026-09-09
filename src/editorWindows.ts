import type { WorkbenchProps } from "./types";

export interface EditorWindowPosition { x: number; y: number }
const HOST_KEY = "__prisenaEditorWindows";
const HASH_PREFIX = "#editor-window=";

export function editorWindowId(): string | null {
  if (!window.location.hash.startsWith(HASH_PREFIX)) return null;
  const id = window.location.hash.slice(HASH_PREFIX.length);
  return /^editor-[0-9]+$/.test(id) ? id : null;
}

interface EditorWindowEntry {
  window: Window;
  tabId: string;
  ready: boolean;
  snapshot: WorkbenchProps | null;
  listener: ((snapshot: WorkbenchProps) => void) | null;
  timeout: number;
}

export interface EditorWindowHost {
  connect(id: string, child: Window, receive: (props: WorkbenchProps) => void): () => void;
  returnToMain(id: string, child: Window): void;
}

type OwnerWindow = Window & { [HOST_KEY]?: EditorWindowHost };

export function parentEditorWindowHost(): EditorWindowHost | null {
  try { return (window.opener as OwnerWindow | null)?.[HOST_KEY] ?? null; }
  catch { return null; }
}

/** The opener retains all evidence and actions. Children mount their own UI
 * realm so focus, menus, CodeMirror and drag sensors use their own document. */
export function createEditorWindowHost({ detach, restore, reportError }: {
  detach(tabId: string, windowId: string): boolean;
  restore(windowId: string): void;
  reportError(): void;
}, owner: Window = window) {
  const entries = new Map<string, EditorWindowEntry>();
  let sequence = 0;
  let stopping = false;
  let poll: number | undefined;
  const close = (id: string, returnTabs: boolean) => {
    const entry = entries.get(id);
    if (!entry) return;
    entries.delete(id);
    owner.clearTimeout(entry.timeout);
    if (returnTabs && entry.ready) restore(id);
    if (!entry.window.closed) entry.window.close();
  };
  const host: EditorWindowHost = {
    connect(id, child, receive) {
      const entry = entries.get(id);
      if (!entry || entry.window !== child || stopping) throw new Error("Unknown editor window");
      if (!entry.ready) {
        if (!detach(entry.tabId, id)) {
          close(id, false);
          throw new Error("The Tab is no longer available");
        }
        entry.ready = true;
        owner.clearTimeout(entry.timeout);
      }
      entry.listener = receive;
      if (entry.snapshot) receive(entry.snapshot);
      return () => { if (entry.listener === receive) entry.listener = null; };
    },
    returnToMain(id, child) {
      if (entries.get(id)?.window === child) close(id, !stopping);
    },
  };
  const stop = () => {
    stopping = true;
    owner.clearInterval(poll);
    for (const id of entries.keys()) close(id, true);
    if ((owner as OwnerWindow)[HOST_KEY] === host) delete (owner as OwnerWindow)[HOST_KEY];
    owner.removeEventListener("beforeunload", stop);
  };
  return {
    start() {
      stopping = false;
      (owner as OwnerWindow)[HOST_KEY] = host;
      owner.addEventListener("beforeunload", stop);
      poll = owner.setInterval(() => {
        for (const [id, entry] of entries) if (entry.window.closed) close(id, true);
      }, 500);
      return stop;
    },
    open(tabId: string, position?: EditorWindowPosition) {
      const existing = [...entries.values()].find((entry) => !entry.ready && entry.tabId === tabId);
      if (existing) { existing.window.focus(); return; }
      const id = `editor-${++sequence}`;
      const url = new URL(owner.location.href);
      url.hash = `${HASH_PREFIX}${id}`;
      const x = Math.round(position?.x ?? owner.screenX + 80);
      const y = Math.round(position?.y ?? owner.screenY + 80);
      const child = owner.open(url.href, "_blank", `popup,width=1080,height=700,left=${x},top=${y}`);
      if (!child) { reportError(); return; }
      const timeout = owner.setTimeout(() => {
        if (!entries.get(id)?.ready) { close(id, false); reportError(); }
      }, 15000);
      entries.set(id, { window: child, tabId, ready: false, snapshot: null, listener: null, timeout });
    },
    publish(project: (id: string) => WorkbenchProps | null) {
      for (const [id, entry] of entries) {
        if (!entry.ready) continue;
        const snapshot = project(id);
        if (!snapshot || snapshot.panes.every((pane) => pane.tabs.length === 0)) {
          close(id, true);
          continue;
        }
        entry.snapshot = snapshot;
        entry.listener?.(snapshot);
      }
    },
    returnWindow(id: string) { close(id, true); },
  };
}
