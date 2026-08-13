import { listen, type EventCallback, type EventName, type UnlistenFn } from "@tauri-apps/api/event";

export const NATIVE_MENU_OPEN_FILE_EVENT = "prisena://native-menu/open-file";
export const NATIVE_MENU_OPEN_FOLDER_EVENT = "prisena://native-menu/open-folder";

export type NativeMenuListen = (
  event: EventName,
  handler: EventCallback<null>,
) => Promise<UnlistenFn>;

export interface NativeFileMenuActions {
  openFile(): Promise<void>;
  openFolder(): Promise<void>;
}

/**
 * Project native File-menu commands into the existing picker actions.
 *
 * The native shell emits intent only. The ordinary Workspace action remains
 * the sole owner of admission, picker response handling, Session creation,
 * error projection, and Workspace Root replacement.
 */
export async function connectNativeFileMenu(
  actions: NativeFileMenuActions,
  listenForEvent: NativeMenuListen = listen,
): Promise<UnlistenFn> {
  const unlisten: UnlistenFn[] = [];
  try {
    unlisten.push(await listenForEvent(
      NATIVE_MENU_OPEN_FILE_EVENT,
      () => { void actions.openFile(); },
    ));
    unlisten.push(await listenForEvent(
      NATIVE_MENU_OPEN_FOLDER_EVENT,
      () => { void actions.openFolder(); },
    ));
  } catch (error) {
    for (const disconnect of unlisten) disconnect();
    throw error;
  }

  let connected = true;
  return () => {
    if (!connected) return;
    connected = false;
    for (const disconnect of unlisten) disconnect();
  };
}
