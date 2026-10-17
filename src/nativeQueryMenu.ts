import { invoke } from "@tauri-apps/api/core";
import { listen, type EventCallback, type EventName, type Options, type UnlistenFn } from "@tauri-apps/api/event";
import type { QueryMenuCommand, QueryMenuStateRequest } from "./generated/wire/types";
import { validateQueryMenuEvent } from "./generated/wire/validators";

/**
 * The native Query menu (#658), seen from the WebView: the commands it emits
 * and the report of which of its entries apply. `src-tauri/src/query_menu.rs`
 * owns the menu itself.
 */
export const NATIVE_MENU_QUERY_EVENT = "prisena://native-menu/query";

export type NativeQueryMenuListen = (
  event: EventName,
  handler: EventCallback<unknown>,
  options?: Options,
) => Promise<UnlistenFn>;

/**
 * Hand each chosen Query menu item to the window that was frontmost (D3).
 * The shell emits it to that window's Workspace owner only, naming the
 * Editor Window when one was frontmost (`presentingWindow`), as the File
 * menu does; a payload its generated validator refuses is dropped rather
 * than given to some other window.
 */
export async function connectNativeQueryMenu(
  deliver: (command: QueryMenuCommand, presentingWindow: string | null) => void,
  listenForEvent: NativeQueryMenuListen = listen,
  ownerLabel?: string,
): Promise<UnlistenFn> {
  return listenForEvent(NATIVE_MENU_QUERY_EVENT, ({ payload }) => {
    if (!validateQueryMenuEvent(payload)) return;
    deliver(payload.command, payload.presentingWindow ?? null);
  }, ownerLabel === undefined ? undefined : {
    target: { kind: "WebviewWindow", label: ownerLabel },
  });
}

const menuCommandListeners = new Set<(command: QueryMenuCommand) => void>();

/**
 * Give a Query menu command to this realm's window. Each window — the owner
 * and every Editor Window — is its own realm with one Workbench, which
 * decides the command as it decides the key, against its own active Tab and
 * its own open dialog, menu or popover.
 */
export function deliverQueryMenuCommand(command: QueryMenuCommand): void {
  for (const listener of [...menuCommandListeners]) listener(command);
}

export function subscribeQueryMenuCommands(listener: (command: QueryMenuCommand) => void): () => void {
  menuCommandListeners.add(listener);
  return () => { menuCommandListeners.delete(listener); };
}

/**
 * A Workspace owner's reports of the Query menu entries its focused window's
 * active Tab offers (D2). An unchanged report is not sent again, at most one
 * report is in flight, and only the latest waiting one follows it. A failed
 * report is sent again with the next change.
 */
export function createQueryMenuStateClient(
  send: (request: QueryMenuStateRequest) => Promise<void>,
) {
  let sent: string | null = null;
  let waiting: readonly QueryMenuCommand[] | null = null;
  let running = false;
  const drain = async () => {
    if (running || waiting === null) return;
    const enabled = waiting;
    waiting = null;
    const key = enabled.join(" ");
    if (key === sent) return;
    running = true;
    try {
      await send({ enabled: [...enabled] });
      sent = key;
    } catch {
      sent = null;
    } finally {
      running = false;
    }
    await drain();
  };
  return {
    update(enabled: readonly QueryMenuCommand[]) {
      waiting = enabled;
      void drain();
    },
  };
}

export const nativeQueryMenuState = createQueryMenuStateClient(
  (request) => invoke<void>("update_query_menu", { request }),
);
