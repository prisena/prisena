import { listen, type EventCallback, type EventName, type UnlistenFn } from "@tauri-apps/api/event";

export const NATIVE_MENU_OPEN_SETTINGS_EVENT =
  "prisena://native-menu/open-settings";

export type NativeMenuListen = (
  event: EventName,
  handler: EventCallback<null>,
) => Promise<UnlistenFn>;

/**
 * Project the native Settings menu command into the Window's own surface.
 *
 * The native shell emits intent only; presentation stays Window-local, so the
 * menu never reaches across Windows or opens a second settings owner.
 */
export async function connectNativeSettingsMenu(
  openSettings: () => void,
  listenForEvent: NativeMenuListen = listen,
): Promise<UnlistenFn> {
  return listenForEvent(NATIVE_MENU_OPEN_SETTINGS_EVENT, () => {
    openSettings();
  });
}
