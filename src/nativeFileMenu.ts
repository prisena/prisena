import { listen, type EventCallback, type EventName, type Options, type UnlistenFn } from "@tauri-apps/api/event";

export const NATIVE_MENU_OPEN_FILE_EVENT = "prisena://native-menu/open-file";
export const NATIVE_MENU_OPEN_FOLDER_EVENT = "prisena://native-menu/open-folder";

export type NativeMenuListen = (
  event: EventName,
  handler: EventCallback<unknown>,
  options?: Options,
) => Promise<UnlistenFn>;

export interface NativeFileMenuActions {
  openFile(presentingWindow?: string): Promise<void>;
  openFolder(presentingWindow?: string): Promise<void>;
}

function pickerOrigin(payload: unknown): string | null | undefined {
  if (payload === null) return null;
  if (typeof payload !== "object" || Array.isArray(payload)) return undefined;
  if (Object.keys(payload).length !== 1 || !("presentingWindow" in payload)) return undefined;
  const { presentingWindow } = payload;
  return typeof presentingWindow === "string" && /^[a-zA-Z0-9\-/:_]+$/.test(presentingWindow)
    ? presentingWindow
    : undefined;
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
