import { listen, type EventCallback, type EventName, type Options, type UnlistenFn } from "@tauri-apps/api/event";
import { validateNativeMenuEventTarget } from "./generated/wire/validators";
import { BUILD_REMOTE_SOURCES } from "./buildSelection";

export const NATIVE_MENU_OPEN_FILE_EVENT = "prisena://native-menu/open-file";
export const NATIVE_MENU_OPEN_FOLDER_EVENT = "prisena://native-menu/open-folder";
const NATIVE_MENU_OPEN_LOOPBACK_EVENT = "prisena://native-menu/open-loopback";

export type NativeMenuListen = (
  event: EventName,
  handler: EventCallback<unknown>,
  options?: Options,
) => Promise<UnlistenFn>;

export interface NativeFileMenuActions {
  openFile(presentingWindow?: string): Promise<void>;
  openFolder(presentingWindow?: string): Promise<void>;
  openLoopback?(presentingWindow?: string): Promise<void>;
}

/** The Editor Window that asked (`null`: the owner itself); `undefined` refuses the payload. */
function pickerOrigin(payload: unknown): string | null | undefined {
  if (payload === null) return null;
  return validateNativeMenuEventTarget(payload) ? payload.presentingWindow : undefined;
}

/**
 * Project native File-menu commands into the existing picker actions.
 *
 * The native shell emits intent only. The ordinary Workspace action remains
 * the sole owner of admission, picker response handling, Session creation,
 * error projection, and Workspace Root replacement.
 * The subscription targets that Workspace's owner, while the payload keeps the
 * focused native Window as the picker presenter and the destination for the Tab.
 */
export async function connectNativeFileMenu(
  actions: NativeFileMenuActions,
  listenForEvent: NativeMenuListen = listen,
  ownerLabel?: string,
): Promise<UnlistenFn> {
  const unlisten: UnlistenFn[] = [];
  const options: Options | undefined = ownerLabel === undefined
    ? undefined
    : { target: { kind: "WebviewWindow", label: ownerLabel } };
  try {
    unlisten.push(await listenForEvent(
      NATIVE_MENU_OPEN_FILE_EVENT,
      ({ payload }) => {
        const origin = pickerOrigin(payload);
        if (origin !== undefined) void actions.openFile(origin ?? undefined);
      },
      options,
    ));
    if (BUILD_REMOTE_SOURCES && actions.openLoopback) {
      const openLoopback = actions.openLoopback;
      unlisten.push(await listenForEvent(
        NATIVE_MENU_OPEN_LOOPBACK_EVENT,
        ({ payload }) => {
          const origin = pickerOrigin(payload);
          if (origin !== undefined) void openLoopback(origin ?? undefined);
        },
        options,
      ));
    }
    unlisten.push(await listenForEvent(
      NATIVE_MENU_OPEN_FOLDER_EVENT,
      ({ payload }) => {
        const origin = pickerOrigin(payload);
        if (origin !== undefined) void actions.openFolder(origin ?? undefined);
      },
      options,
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
