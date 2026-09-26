import type { WorkerPresentationBinding } from "../types";
import {
  isSessionTab,
  sessionIsLive,
  type InspectorWorkspaceState,
} from "./workspaceState";

export interface PluginSessionLease {
  readonly sessionId: string;
  readonly producer: Readonly<WorkerPresentationBinding> | null;
  readonly signal: AbortSignal;
  /** Rechecks the owner Workspace; a failed check aborts this lease. */
  current(): boolean;
  /** Ends only this frontend lease, never a native Job or Session. */
  release(): void;
}

export interface PluginTabLease extends PluginSessionLease {
  readonly tabId: string;
}

interface HeldLease {
  readonly controller: AbortController;
  readonly valid: () => boolean;
}

function sameProducer(
  current: WorkerPresentationBinding | null,
  bound: Readonly<WorkerPresentationBinding> | null,
): boolean {
  return current === null || bound === null
    ? current === bound
    : current.workerGroupId === bound.workerGroupId
      && current.entryReference === bound.entryReference
      && current.epochReference === bound.epochReference;
}

/** Owner-only Module: plugins receive leases, never the Workspace reader. */
export class WorkbenchPluginLifetimes {
  readonly #readWorkspace: () => InspectorWorkspaceState;
  readonly #leases = new Set<HeldLease>();
  #active = true;
  #disposed = false;

  constructor(readWorkspace: () => InspectorWorkspaceState) {
    this.#readWorkspace = readWorkspace;
  }

  /** Diagnostic count only; exposes neither handles nor state. */
  get activeLeaseCount(): number { return this.#leases.size; }

  acquireSession(sessionId: string): PluginSessionLease | null {
    const state = this.#readWorkspace();
    const session = state.sessions[sessionId];
    if (!this.#active || this.#disposed || !session || !sessionIsLive(session)
      || session.overview.targetKind !== "parquetFile") return null;
    const producer = session.worker ?? session.overview.worker ?? null;
    const bound = producer ? Object.freeze({ ...producer }) : null;
    const valid = () => this.#sessionCurrent(sessionId, bound);
    return this.#mint({ sessionId, producer: bound }, valid);
  }

  acquireTab(sessionId: string, tabId: string): PluginTabLease | null {
    const state = this.#readWorkspace();
    const tab = state.tabs[tabId];
    const session = state.sessions[sessionId];
    if (!this.#active || this.#disposed || !tab || !isSessionTab(tab) || tab.sessionId !== sessionId
      || !session || !sessionIsLive(session)
      || session.overview.targetKind !== "parquetFile") return null;
    const producer = session.worker ?? session.overview.worker ?? null;
    const bound = producer ? Object.freeze({ ...producer }) : null;
    const valid = () => {
      const current = this.#readWorkspace().tabs[tabId];
      return this.#sessionCurrent(sessionId, bound)
        && current !== undefined && isSessionTab(current)
        && current.sessionId === sessionId;
    };
    return this.#mint({ sessionId, tabId, producer: bound }, valid);
  }

  /** The reducer calls this after every accepted owner transition. */
  reconcile(): void {
    for (const lease of [...this.#leases]) {
      if (!lease.valid()) this.#end(lease);
    }
  }

  /** React effect setup may follow a StrictMode cleanup on the same owner. */
  activate(): void {
    if (!this.#disposed) this.#active = true;
  }

  /** Owner effect cleanup invalidates old work without permanently sealing the owner. */
  deactivate(): void {
    this.#active = false;
    for (const lease of [...this.#leases]) this.#end(lease);
  }

  /** Explicit permanent owner teardown aborts only this owner's frontend leases. */
  dispose(): void {
    if (this.#disposed) return;
    this.#disposed = true;
    this.deactivate();
  }

  #sessionCurrent(
    sessionId: string,
    producer: Readonly<WorkerPresentationBinding> | null,
  ): boolean {
    if (!this.#active || this.#disposed) return false;
    const session = this.#readWorkspace().sessions[sessionId];
    return Boolean(session && sessionIsLive(session)
      && session.overview.targetKind === "parquetFile"
      && sameProducer(session.worker ?? session.overview.worker ?? null, producer));
  }

  #mint<Identity extends { sessionId: string; producer: Readonly<WorkerPresentationBinding> | null }>(
    identity: Identity,
    valid: () => boolean,
  ): Identity & Pick<PluginSessionLease, "signal" | "current" | "release"> {
    const lease: HeldLease = { controller: new AbortController(), valid };
    this.#leases.add(lease);
    const release = () => this.#end(lease);
    return Object.freeze({
      ...identity,
      signal: lease.controller.signal,
      current: () => {
        if (lease.controller.signal.aborted || !valid()) {
          release();
          return false;
        }
        return true;
      },
      release,
    });
  }

  #end(lease: HeldLease): void {
    if (!this.#leases.delete(lease)) return;
    lease.controller.abort();
  }
}
