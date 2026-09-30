import { invoke } from "@tauri-apps/api/core";
import type { NativeHoverRequest, NativeHoverTip } from "../generated/wire/types";

/**
 * One presentation per WebView. Updates are coalesced, with at most one
 * command in flight. An old picture's disposal cannot dismiss a newer
 * picture's reading, and a dismiss always follows any pending show.
 */
export function createNativeHoverClient(send: (request: NativeHoverRequest) => Promise<void>) {
  let owner: object | null = null;
  let desired: NativeHoverRequest = { kind: "hide" };
  let sent: NativeHoverRequest = desired;
  let running = false;
  let failed = false;
  let timer: ReturnType<typeof setTimeout> | null = null;
  const listeners = new Set<() => void>();

  const drain = async () => {
    if (running || failed || sent === desired) return;
    running = true;
    const request = desired;
    try {
      await send(request);
      sent = request;
    } catch {
      failed = true;
      if (timer !== null) clearTimeout(timer);
      timer = null;
      // The DOM reading takes over. Clear any previously shown native panel.
      await send({ kind: "hide" }).catch(() => undefined);
      for (const listener of listeners) listener();
    } finally {
      running = false;
    }
    if (!failed && sent !== desired) schedule(desired.kind === "hide" ? 0 : 40);
  };
  const schedule = (delay: number) => {
    if (failed) return;
    if (timer !== null) clearTimeout(timer);
    timer = setTimeout(() => { timer = null; void drain(); }, delay);
  };
  return {
    getSnapshot: () => !failed,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
    show(nextOwner: object, tip: NativeHoverTip) {
      owner = nextOwner;
      desired = { kind: "show", tip };
      if (timer !== null) clearTimeout(timer);
      timer = null;
      void drain();
    },
    move(currentOwner: object, x: number, y: number) {
      if (owner !== currentOwner || desired.kind !== "show" || failed) return;
      desired = { kind: "show", tip: { ...desired.tip, anchor: { x, y } } };
      // A continuous pointer stream must not keep postponing its update.
      if (timer === null) schedule(40);
    },
    hide(currentOwner: object) {
      if (owner !== currentOwner) return;
      owner = null;
      desired = { kind: "hide" };
      if (timer !== null) clearTimeout(timer);
      timer = null;
      void drain();
    },
  };
}

export const nativeHover = createNativeHoverClient((request) => invoke<void>("update_native_hover", { request }));
