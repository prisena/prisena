import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { validateWire } from "./api/wire";
import type { FinderOpenState, FinderOpenStateRequest } from "./generated/wire/types";
import { validateFinderOpenState } from "./generated/wire/validators";

const PENDING_EVENT = "prisena:finder-open-pending";

function listenForFinderOpen(owner: string, wake: () => void): Promise<() => void> {
  return listen(PENDING_EVENT, wake, { target: { kind: "WebviewWindow", label: owner } });
}

async function readFinderOpen(finishedIntentId?: string): Promise<FinderOpenState> {
  const request: FinderOpenStateRequest = { finishedIntentId: finishedIntentId ?? null };
  return validateWire(await invoke("next_finder_open", { request }), validateFinderOpenState, "Finder Open state");
}

interface FinderOpenReceiverOptions {
  owner: string;
  isReady(): boolean;
  subscribeToReadiness(wake: () => void): () => void;
  open(intentId: string): Promise<void>;
  reportDropped(count: number): void;
  reportError(error: unknown): void;
  listenPending?: typeof listenForFinderOpen;
  read?: typeof readFinderOpen;
}

/** One intake per Workbench document, including React StrictMode effect replay. */
export function createFinderOpenReceiver({
  owner,
  isReady,
  subscribeToReadiness,
  open,
  reportDropped,
  reportError,
  listenPending = listenForFinderOpen,
  read = readFinderOpen,
}: FinderOpenReceiverOptions) {
  let listening = false;
  let draining = false;
  let wakePending = false;
  let finishedIntentId: string | undefined;
  let dropped = 0;

  async function drain() {
    if (!wakePending || draining || !listening || !isReady()) return;
    draining = true;
    try {
      while (listening && isReady() && wakePending) {
        wakePending = false;
        let state: FinderOpenState;
        try {
          state = await read(finishedIntentId);
        } catch (error) {
          if (listening) reportError(error);
          continue;
        }
        finishedIntentId = undefined;
        dropped += state.dropped;
        // An in-flight read may settle after effect cleanup. The head is
        // still in native state until claimed or explicitly acknowledged.
        if (!listening) break;
        if (!isReady()) {
          wakePending = true;
          break;
        }
        if (dropped > 0) {
          reportDropped(dropped);
          dropped = 0;
        }
        const intentId = state.nextIntentId;
        if (intentId === null) continue;
        try {
          await open(intentId);
        } catch (error) {
          if (listening) reportError(error);
        } finally {
          // Also settle attempts that failed before issuing a native claim.
          finishedIntentId = intentId;
          wakePending = true;
        }
      }
    } finally {
      draining = false;
    }
  }

  function wake() {
    wakePending = true;
    void drain();
  }

  return {
    resume() { void drain(); },
    connect(): () => void {
      let active = true;
      let unlisten: (() => void) | undefined;
      const unsubscribe = subscribeToReadiness(wake);
      void listenPending(owner, () => { if (active) wake(); }).then((disconnect) => {
        if (!active) {
          disconnect();
          return;
        }
        unlisten = disconnect;
        listening = true;
        wake();
      }, (error) => {
        if (active) reportError(error);
      });
      return () => {
        active = false;
        listening = false;
        unlisten?.();
        unsubscribe();
      };
    },
  };
}
