import { listen } from "@tauri-apps/api/event";
import { editorWindowId, parentEditorWindowHost, type ApplicationRealmEventName } from "../editorWindows";

/** Editor popup IPC arrives as its opener (ADR-0120), so its callback must live there too. */
export function listenApplicationRealmEvent(
  name: ApplicationRealmEventName,
  receive: (payload: unknown) => void,
  documentWindow: Window = window,
): Promise<() => void> {
  const id = editorWindowId(documentWindow.location.hash);
  if (id) {
    const host = parentEditorWindowHost(documentWindow);
    if (!host) return Promise.reject(new Error("applicationEventUnavailable"));
    return host.listenApplicationEvent(id, documentWindow, name, receive);
  }
  return listen<unknown>(name, event => receive(event.payload));
}
