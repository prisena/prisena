import {
  admitFormatCapabilityDirectory,
  compareRevisions,
  decodeFormatCapabilityDirectory,
  decodeFormatCapabilityInvalidation,
  type AdmittedCapabilityDirectory,
} from "./directory";
import {
  createFormatCapabilities,
  directoryAdmissionPlugins,
  type FormatCapabilityInputs,
  type PluginDefaults,
} from "./registry";
import type {
  FormatCapabilities,
  FormatCapabilityPhase,
  FormatFrontendModule,
} from "./types";

/** Why this realm cannot trust its directory even though it may still show one. */
export type FormatCapabilitySyncFaultCode =
  | "listenFailed"
  | "readFailed"
  | "decodeFailed"
  | "revisionUnreachable";

export interface FormatCapabilitySyncFault {
  readonly code: FormatCapabilitySyncFaultCode;
  /** A fixed safe native code when the rejection carried one; never raw text. */
  readonly detail: string | null;
}

/**
 * One realm's immutable view of the live directory. A new frozen object
 * replaces the old one on every transition so React consumers rerender from
 * one subscription rather than from listeners of their own.
 */
export interface FormatCapabilityRealmState {
  readonly phase: FormatCapabilityPhase;
  readonly admitted: AdmittedCapabilityDirectory | null;
  readonly fault: FormatCapabilitySyncFault | null;
  readonly capabilities: FormatCapabilities;
  /** The Worker entry whose retry is in flight, if any. */
  readonly retryingEntryReference: string | null;
}

export type FormatCapabilityRetryOutcome =
  | { readonly kind: "applied" }
  | { readonly kind: "rejected"; readonly code: string | null }
  | { readonly kind: "busy" }
  | { readonly kind: "stopped" };

export interface FormatCapabilityStoreDependencies {
  /** Install the application-wide revision listener; resolves once installed. */
  listen(handler: (payload: unknown) => void): Promise<() => void>;
  /** Read the complete authoritative directory. */
  read(): Promise<unknown>;
  /** Ask native code to retry one failed entry at its exact State Revision. */
  retry(request: { entryReference: string; stateRevision: string }): Promise<unknown>;
  modules?: readonly FormatFrontendModule[];
  /**
   * Realm focus/visibility recovery point for a final missed event. Omitted
   * in tests and non-browser realms; never a polling loop.
   */
  onVisible?(handler: () => void): () => void;
  /** How many consecutive rereads may chase a signalled Revision before faulting. */
  maxConsecutiveRereads?: number;
}

export interface FormatCapabilityStore {
  /** New-request presentation defaults by format; Session producer scopes win. */
  setDefaultPlugins(defaults: PluginDefaults): void;
  getSnapshot(): FormatCapabilityRealmState;
  subscribe(listener: () => void): () => void;
  /** Subscribe before the first authoritative read; resolves after that read settles. */
  start(): Promise<void>;
  /** Tear the listener down and ignore every in-flight result. */
  stop(): void;
  /** One coalesced authoritative reread. */
  refresh(): Promise<void>;
  retryWorker(entryReference: string, stateRevision: string): Promise<FormatCapabilityRetryOutcome>;
}

const SAFE_NATIVE_CODE = /^[A-Za-z][A-Za-z0-9]{0,63}$/;
const DEFAULT_MAX_CONSECUTIVE_REREADS = 4;

/** Keep a typed native rejection code and drop everything else. */
export function safeNativeCode(error: unknown): string | null {
  const text = typeof error === "string"
    ? error
    : error instanceof Error
      ? error.message
      : null;
  return text !== null && SAFE_NATIVE_CODE.test(text) ? text : null;
}

/** The ordinary browser recovery point: window focus and tab visibility. */
export function windowVisibility(handler: () => void): () => void {
  if (
    typeof window === "undefined"
    || typeof document === "undefined"
    || typeof window.addEventListener !== "function"
    || typeof document.addEventListener !== "function"
  ) return () => {};
  const onVisibility = () => {
    if (document.visibilityState === "visible") handler();
  };
  window.addEventListener("focus", handler);
  document.addEventListener("visibilitychange", onVisibility);
  return () => {
    window.removeEventListener("focus", handler);
    document.removeEventListener("visibilitychange", onVisibility);
  };
}

type ReadOutcome = "applied" | "stale" | "invalid" | "failed";

function samePluginDefaults(left: PluginDefaults, right: PluginDefaults): boolean {
  const keys = new Set([...Object.keys(left), ...Object.keys(right)]);
  return [...keys].every((key) => Object.hasOwn(left, key) === Object.hasOwn(right, key)
    && left[key] === right[key]);
}

export function createFormatCapabilityStore(
  dependencies: FormatCapabilityStoreDependencies,
): FormatCapabilityStore {
  const modules = dependencies.modules;
  const admissionPlugins = directoryAdmissionPlugins(modules);
  const maxConsecutiveRereads = dependencies.maxConsecutiveRereads ?? DEFAULT_MAX_CONSECUTIVE_REREADS;
  const listeners = new Set<() => void>();

  let defaultPlugins: FormatCapabilityInputs["defaultPlugins"];
  let admitted: AdmittedCapabilityDirectory | null = null;
  let fault: FormatCapabilitySyncFault | null = null;
  // A realm without its revision listener cannot trust any later snapshot:
  // the fault outlives successful reads until refresh installs the listener.
  let listenerMissing = false;
  let retryingEntryReference: string | null = null;
  let state = freezeState("syncing");

  let stopped = true;
  let lifetime = 0;
  let unlisten: (() => void) | null = null;
  let stopVisibility: (() => void) | null = null;
  let reading: Promise<void> | null = null;
  let rereadRequested = false;
  let consecutiveRereads = 0;
  let highestSignalled: { streamId: string; revision: string } | null = null;

  function effectiveFault(): FormatCapabilitySyncFault | null {
    if (fault !== null) return fault;
    return listenerMissing ? Object.freeze({ code: "listenFailed" as const, detail: null }) : null;
  }

  function freezeState(phase: FormatCapabilityPhase): FormatCapabilityRealmState {
    const current = effectiveFault();
    const inputs: FormatCapabilityInputs = { phase, admitted, fault: current, defaultPlugins };
    return Object.freeze({
      phase,
      admitted,
      fault: current,
      capabilities: createFormatCapabilities(inputs, modules),
      retryingEntryReference,
    });
  }

  function publish(): void {
    const phase: FormatCapabilityPhase = effectiveFault() !== null
      ? "faulted"
      : admitted === null
        ? "syncing"
        : "synced";
    state = freezeState(phase);
    for (const listener of [...listeners]) listener();
  }

  function setFault(code: FormatCapabilitySyncFaultCode, detail: string | null = null): void {
    fault = Object.freeze({ code, detail });
    publish();
  }

  function currentRevision(): { streamId: string; revision: string } | null {
    const directory = admitted?.directory;
    return directory ? { streamId: directory.streamId, revision: directory.revision } : null;
  }

  function applyDirectoryValue(value: unknown): ReadOutcome {
    let directory;
    try {
      directory = decodeFormatCapabilityDirectory(value);
    } catch {
      setFault("decodeFailed");
      return "invalid";
    }
    const current = currentRevision();
    if (current !== null && current.streamId === directory.streamId) {
      const order = compareRevisions(directory.revision, current.revision);
      if (order < 0) return "stale";
      if (order === 0) {
        // Nothing newer, but a valid authoritative answer clears a local fault.
        if (fault !== null) {
          fault = null;
          publish();
        }
        return "stale";
      }
    }
    admitted = admitFormatCapabilityDirectory(directory, admissionPlugins);
    fault = null;
    if (highestSignalled !== null && highestSignalled.streamId !== directory.streamId) {
      highestSignalled = null;
    }
    publish();
    return "applied";
  }

  function behindSignalled(): boolean {
    if (highestSignalled === null) return false;
    const current = currentRevision();
    if (current === null) return true;
    if (current.streamId !== highestSignalled.streamId) return true;
    return compareRevisions(current.revision, highestSignalled.revision) < 0;
  }

  async function readOnce(startedIn: number): Promise<ReadOutcome> {
    let value: unknown;
    try {
      value = await dependencies.read();
    } catch (error) {
      if (stopped || startedIn !== lifetime) return "failed";
      setFault("readFailed", safeNativeCode(error));
      return "failed";
    }
    if (stopped || startedIn !== lifetime) return "failed";
    return applyDirectoryValue(value);
  }

  async function runReads(startedIn: number): Promise<void> {
    do {
      rereadRequested = false;
      const outcome = await readOnce(startedIn);
      if (stopped || startedIn !== lifetime) return;
      if (outcome === "applied" || outcome === "stale") {
        if (behindSignalled()) {
          consecutiveRereads += 1;
          if (consecutiveRereads > maxConsecutiveRereads) {
            consecutiveRereads = 0;
            highestSignalled = null;
            setFault("revisionUnreachable");
          } else {
            rereadRequested = true;
          }
        } else {
          consecutiveRereads = 0;
        }
      } else {
        consecutiveRereads = 0;
      }
    } while (rereadRequested);
  }

  function scheduleRead(): Promise<void> {
    if (stopped) return Promise.resolve();
    if (reading !== null) {
      rereadRequested = true;
      return reading;
    }
    const startedIn = lifetime;
    const run = runReads(startedIn).finally(() => {
      if (reading === run) reading = null;
    });
    reading = run;
    return run;
  }

  function onInvalidation(payload: unknown): void {
    if (stopped) return;
    let invalidation;
    try {
      invalidation = decodeFormatCapabilityInvalidation(payload);
    } catch {
      // A malformed hint still means the directory may have moved.
      void scheduleRead();
      return;
    }
    const current = currentRevision();
    if (current !== null && current.streamId === invalidation.streamId) {
      if (compareRevisions(invalidation.revision, current.revision) <= 0) return;
    }
    if (
      highestSignalled === null
      || highestSignalled.streamId !== invalidation.streamId
      || compareRevisions(invalidation.revision, highestSignalled.revision) > 0
    ) {
      highestSignalled = invalidation;
    }
    void scheduleRead();
  }

  async function installListener(startedIn: number): Promise<void> {
    if (unlisten !== null) return;
    try {
      const dispose = await dependencies.listen(onInvalidation);
      if (stopped || startedIn !== lifetime) {
        dispose();
        return;
      }
      unlisten = dispose;
    } catch {
      if (stopped || startedIn !== lifetime) return;
      listenerMissing = true;
      publish();
    }
  }

  return {
    setDefaultPlugins(defaults) {
      if (defaultPlugins !== undefined && samePluginDefaults(defaultPlugins, defaults)) return;
      defaultPlugins = Object.freeze({ ...defaults });
      publish();
    },
    getSnapshot: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    async start() {
      if (!stopped) return;
      stopped = false;
      lifetime += 1;
      const startedIn = lifetime;
      stopVisibility = dependencies.onVisible?.(() => {
        void scheduleRead();
      }) ?? null;
      await installListener(startedIn);
      if (stopped || startedIn !== lifetime) return;
      await scheduleRead();
    },
    stop() {
      if (stopped) return;
      stopped = true;
      lifetime += 1;
      unlisten?.();
      unlisten = null;
      listenerMissing = false;
      stopVisibility?.();
      stopVisibility = null;
      reading = null;
      rereadRequested = false;
      highestSignalled = null;
      consecutiveRereads = 0;
    },
    async refresh() {
      if (stopped) return;
      const startedIn = lifetime;
      if (unlisten === null) {
        await installListener(startedIn);
        if (stopped || startedIn !== lifetime) return;
        if (unlisten !== null && listenerMissing) {
          listenerMissing = false;
          publish();
        }
      }
      await scheduleRead();
    },
    async retryWorker(entryReference, stateRevision) {
      if (stopped) return { kind: "stopped" };
      if (retryingEntryReference !== null) return { kind: "busy" };
      const startedIn = lifetime;
      retryingEntryReference = entryReference;
      publish();
      try {
        const value = await dependencies.retry({ entryReference, stateRevision });
        if (stopped || startedIn !== lifetime) return { kind: "stopped" };
        retryingEntryReference = null;
        const outcome = applyDirectoryValue(value);
        if (outcome === "stale") publish();
        return { kind: "applied" };
      } catch (error) {
        if (stopped || startedIn !== lifetime) return { kind: "stopped" };
        retryingEntryReference = null;
        publish();
        // A stale State Revision or any typed rejection means the directory
        // moved past this realm: refetch instead of applying the old click.
        void scheduleRead();
        return { kind: "rejected", code: safeNativeCode(error) };
      }
    },
  };
}

/**
 * A store whose snapshot never changes. Tests and fixtures use it to mount
 * the ordinary provider around an explicit capability facade.
 */
export function createFixedFormatCapabilityStore(
  capabilities: FormatCapabilities,
): FormatCapabilityStore {
  const state: FormatCapabilityRealmState = Object.freeze({
    phase: capabilities.phase,
    admitted: null,
    fault: null,
    capabilities,
    retryingEntryReference: null,
  });
  return {
    getSnapshot: () => state,
    setDefaultPlugins: () => {},
    subscribe: () => () => {},
    start: async () => {},
    stop: () => {},
    refresh: async () => {},
    retryWorker: async () => ({ kind: "rejected", code: null }),
  };
}
