import { invoke } from "@tauri-apps/api/core";
import { listenApplicationRealmEvent } from "./api/applicationRealmEvents";
import { isTauri } from "./api/realm";
import { validateWire } from "./api/wire";
import { editorWindowId, parentEditorWindowHost } from "./editorWindows";
import type {
  WorkbenchLayoutState,
  WorkbenchStateView,
} from "./generated/wire/types";
import {
  validatePresentationChoiceChanged,
  validateWorkbenchStateView,
} from "./generated/wire/validators";
import {
  scopePresentationMemory,
  type PresentationMemory,
} from "./shared/presentationMemory";

/**
 * The window's side of the Workbench State Document (ADR-0173): what the
 * reader left the Workbench looking like, read once when the window starts.
 *
 * The remembered Tool Dock layout is only ever a starting point: the window
 * that owns a layout hands every change back, a moment after the reader stops
 * changing it, and the native Host keeps the last one any Workspace window
 * sent. Presentation choices apply in this window at once and reach the Host
 * a moment later; every window hears the change, so a control on screen
 * anywhere follows it.
 *
 * A window that cannot read the document starts from the defaults — the
 * remembered state is a convenience, never a reason to withhold a window.
 */

export const PRESENTATION_CHOICE_CHANGED_EVENT =
  "prisena://workbench-state/presentation-choice-changed";

/** How long a window waits for the document before starting from defaults. */
export const WORKBENCH_STATE_READ_TIMEOUT_MS = 1_500;
/** A dragged sash or a run of clicks is one write, after the reader pauses. */
export const WORKBENCH_LAYOUT_WRITE_DELAY_MS = 400;
export const PRESENTATION_CHOICE_WRITE_DELAY_MS = 250;

/** How this realm reaches the document. The Browser Mock keeps it for the page only. */
export interface WorkbenchStateBridge {
  read(): Promise<unknown>;
  rememberLayout(layout: WorkbenchLayoutState): Promise<unknown>;
  rememberChoice(key: string, choice: string | null): Promise<unknown>;
  /** Hear choices other windows remembered. */
  listen(receive: (payload: unknown) => void): Promise<() => void>;
}

const nativeBridge: WorkbenchStateBridge = {
  read: () => invoke<unknown>("read_workbench_state"),
  rememberLayout: (layout) => invoke("remember_workbench_layout", { request: { layout } }),
  rememberChoice: (key, choice) => invoke("remember_presentation_choice", { request: { key, choice } }),
  listen: (receive) => listenApplicationRealmEvent(PRESENTATION_CHOICE_CHANGED_EVENT, receive),
};

/**
 * The Browser Mock's document lives as long as the page: it never persists
 * and never reaches another window, so presentation can be exercised without
 * pretending a restart was.
 */
export function createBrowserMockWorkbenchStateBridge(): WorkbenchStateBridge {
  let layout: WorkbenchLayoutState | null = null;
  const presentation: Record<string, string> = {};
  return {
    read: async () => ({ layout, presentation: { ...presentation } }) satisfies WorkbenchStateView,
    async rememberLayout(next) {
      layout = next;
    },
    async rememberChoice(key, choice) {
      if (choice === null) delete presentation[key];
      else presentation[key] = choice;
    },
    listen: async () => () => {},
  };
}

interface WorkbenchStateRealm {
  bridge: WorkbenchStateBridge;
  loading: Promise<void> | null;
  layout: WorkbenchLayoutState | null;
  /** The layout last read or handed to the Host, as JSON, so a repeat is not a write. */
  lastLayout: string | null;
  pendingLayout: WorkbenchLayoutState | null;
  layoutTimer: ReturnType<typeof setTimeout> | null;
  readonly choices: Map<string, string>;
  /** Choices this window changed that the Host has not acknowledged yet. */
  readonly pendingChoices: Map<string, string | null>;
  /** One timer per key, so a dragged rail never holds back another choice. */
  readonly choiceTimers: Map<string, ReturnType<typeof setTimeout>>;
  readonly unacknowledged: Map<string, number>;
  stopListening: (() => void) | null;
}

/** The surfaces reading choices; they outlive a test's realm reset. */
const listeners = new Set<() => void>();

function createRealm(bridge: WorkbenchStateBridge): WorkbenchStateRealm {
  return {
    bridge,
    loading: null,
    layout: null,
    lastLayout: null,
    pendingLayout: null,
    layoutTimer: null,
    choices: new Map(),
    pendingChoices: new Map(),
    choiceTimers: new Map(),
    unacknowledged: new Map(),
    stopListening: null,
  };
}

let realm = createRealm(isTauri() ? nativeBridge : createBrowserMockWorkbenchStateBridge());

/**
 * Read the document once for this window. Never rejects: an unreadable,
 * malformed or slow document leaves the defaults in place.
 */
export function loadWorkbenchState(
  { timeoutMs = WORKBENCH_STATE_READ_TIMEOUT_MS }: { readonly timeoutMs?: number } = {},
): Promise<void> {
  const current = realm;
  current.loading ??= readInto(current, timeoutMs);
  return current.loading;
}

async function readInto(target: WorkbenchStateRealm, timeoutMs: number): Promise<void> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<null>((resolve) => {
    timer = setTimeout(() => resolve(null), timeoutMs);
  });
  try {
    const value = await Promise.race([target.bridge.read(), timeout]);
    if (value !== null) {
      const view = validateWire(value, validateWorkbenchStateView, "Workbench state");
      target.layout = view.layout;
      target.lastLayout = view.layout === null ? null : JSON.stringify(view.layout);
      for (const [key, choice] of Object.entries(view.presentation)) {
        if (!target.choices.has(key)) target.choices.set(key, choice);
      }
    }
  } catch {
    // The defaults stand in; the remembered state is never required.
  } finally {
    if (timer !== undefined) clearTimeout(timer);
  }
  if (realm !== target) return;
  notify();
  // Heard in the background: the window never waits on the subscription.
  void listenForChoices(target);
  if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
    window.addEventListener("pagehide", flushWorkbenchState);
  }
}

async function listenForChoices(target: WorkbenchStateRealm): Promise<void> {
  try {
    const stop = await target.bridge.listen((payload) => receiveChoice(target, payload));
    if (realm === target && target.stopListening === null) target.stopListening = stop;
    else stop();
  } catch {
    // Without the event this window keeps its own choices.
  }
}

function receiveChoice(target: WorkbenchStateRealm, payload: unknown): void {
  if (realm !== target) return;
  let change;
  try {
    change = validateWire(payload, validatePresentationChoiceChanged, "Presentation choice");
  } catch {
    return;
  }
  // This window's own unsent or unacknowledged choice is newer than anything
  // another window's echo can carry.
  if (target.pendingChoices.has(change.key) || target.unacknowledged.has(change.key)) return;
  if ((target.choices.get(change.key) ?? null) === change.choice) return;
  if (change.choice === null) target.choices.delete(change.key);
  else target.choices.set(change.key, change.choice);
  notify();
}

function notify(): void {
  for (const listener of [...listeners]) listener();
}

/**
 * The layout a window's Workbench starts from, or `null` for the defaults: in
 * a Workspace window, the layout it last kept, as the Host bounds it; in an
 * Editor Window, the layout its owner requests now, since this realm may have
 * been prepared long before a Tab was torn off into it.
 */
export function rememberedWorkbenchLayout(): WorkbenchLayoutState | null {
  const owner = ownerWorkbenchLayout();
  return owner === undefined ? realm.layout : owner;
}

/**
 * The owner's layout as this realm's own copy, or `undefined` outside an
 * Editor Window or whenever the owner cannot be asked: this realm's own read
 * then stands in.
 */
function ownerWorkbenchLayout(): WorkbenchLayoutState | null | undefined {
  if (typeof window === "undefined") return undefined;
  try {
    const id = editorWindowId(window.location?.hash ?? "");
    const host = id ? parentEditorWindowHost(window) : null;
    if (!id || !host?.workbenchLayout) return undefined;
    const layout = structuredClone(host.workbenchLayout(id, window) ?? null);
    return validateWire({ layout, presentation: {} }, validateWorkbenchStateView, "Owner layout").layout;
  } catch {
    return undefined;
  }
}

/**
 * Keep a Workspace window's layout. Writes after the reader pauses; an
 * unchanged layout is not written.
 */
export function rememberWorkbenchLayout(layout: WorkbenchLayoutState): void {
  const target = realm;
  const serialized = JSON.stringify(layout);
  if (serialized === target.lastLayout) return;
  target.lastLayout = serialized;
  target.layout = layout;
  target.pendingLayout = layout;
  if (target.layoutTimer !== null) clearTimeout(target.layoutTimer);
  target.layoutTimer = setTimeout(() => flushLayout(target), WORKBENCH_LAYOUT_WRITE_DELAY_MS);
}

function flushLayout(target: WorkbenchStateRealm): void {
  if (target.layoutTimer !== null) clearTimeout(target.layoutTimer);
  target.layoutTimer = null;
  const layout = target.pendingLayout;
  target.pendingLayout = null;
  if (layout === null) return;
  void target.bridge.rememberLayout(layout).catch(() => undefined);
}

function flushChoice(target: WorkbenchStateRealm, key: string): void {
  clearTimeout(target.choiceTimers.get(key));
  target.choiceTimers.delete(key);
  if (!target.pendingChoices.has(key)) return;
  const choice = target.pendingChoices.get(key) ?? null;
  target.pendingChoices.delete(key);
  target.unacknowledged.set(key, (target.unacknowledged.get(key) ?? 0) + 1);
  void target.bridge.rememberChoice(key, choice)
    .catch(() => undefined)
    .finally(() => {
      const remaining = (target.unacknowledged.get(key) ?? 1) - 1;
      if (remaining > 0) target.unacknowledged.set(key, remaining);
      else target.unacknowledged.delete(key);
    });
}

/** Send what is waiting now: the window is going away. */
export function flushWorkbenchState(): void {
  flushLayout(realm);
  for (const key of [...realm.pendingChoices.keys()]) flushChoice(realm, key);
}

/**
 * Every remembered presentation choice of this window, by full key. Surfaces
 * receive a scoped part of it, never this root.
 */
export const workbenchPresentationMemory: PresentationMemory = Object.freeze({
  read: (key: string) => realm.choices.get(key) ?? null,
  remember(key: string, choice: string | null) {
    const target = realm;
    if ((target.choices.get(key) ?? null) === choice) return;
    if (choice === null) target.choices.delete(key);
    else target.choices.set(key, choice);
    target.pendingChoices.set(key, choice);
    notify();
    clearTimeout(target.choiceTimers.get(key));
    target.choiceTimers.set(
      key,
      setTimeout(() => flushChoice(target, key), PRESENTATION_CHOICE_WRITE_DELAY_MS),
    );
  },
  subscribe(listener: () => void) {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  },
});

/** The Workbench's own choices: `workbench.<name>`. */
export const WORKBENCH_PRESENTATION = scopePresentationMemory(workbenchPresentationMemory, "workbench");

/** A fresh realm for one test, over `bridge` (the in-memory mock by default). */
export function resetWorkbenchStateForTests(
  bridge: WorkbenchStateBridge = createBrowserMockWorkbenchStateBridge(),
): void {
  const previous = realm;
  if (previous.layoutTimer !== null) clearTimeout(previous.layoutTimer);
  for (const timer of previous.choiceTimers.values()) clearTimeout(timer);
  previous.stopListening?.();
  realm = createRealm(bridge);
  notify();
}
