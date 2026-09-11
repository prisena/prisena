import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { WorkspaceWindowEvent, WorkspaceWindowPlatform } from "../editorWindows";
import { readWorkspaceWindowGeometry } from "./workspaceWindowGeometry";

export function decodeWorkspaceWindowEvent(raw: unknown): WorkspaceWindowEvent {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) throw new Error("Invalid Workspace window event");
  const event = raw as Record<string, unknown>;
  if ((event.kind !== "focused" && event.kind !== "closed")
    || typeof event.nativeLabel !== "string" || !event.nativeLabel) throw new Error("Invalid Workspace window event");
  return { kind: event.kind, nativeLabel: event.nativeLabel };
}

async function control(command: string, nativeLabel: string): Promise<boolean> {
  const result = await invoke<unknown>(command, { nativeLabel });
  if (typeof result !== "boolean") throw new Error("Invalid Workspace window control result");
  return result;
}

/**
 * Move the native window named by `nativeLabel` with the pointer.
 *
 * The label is not optional here, and that is the whole point. WebKit refuses
 * to replace a popup's inherited `ipc` URL-scheme handler (ADR-0120), so every
 * `invoke` from an Editor Window arrives as its opener: an unnamed
 * `start_dragging` moves the Workspace owner, whichever window the gesture
 * started in (ADR-0127). The window plugin's own `label` argument is the
 * naming Tauri already offers, so Prisena adds no command of its own for this.
 */
export function startNativeWindowDrag(nativeLabel: string): Promise<void> {
  return invoke<void>("plugin:window|start_dragging", { label: nativeLabel });
}

/** The owner's native adapter; an Editor Window never invokes these directly. */
export function createNativeWorkspaceWindowPlatform(ownerLabel: string): WorkspaceWindowPlatform {
  return {
    ownerLabel,
    read: readWorkspaceWindowGeometry,
    focus: (nativeLabel) => control("focus_workspace_window", nativeLabel),
    close: (nativeLabel) => control("close_editor_window", nativeLabel),
    async present(nativeLabel, screenPoint, tabOffset) {
      // Native geometry also carries button state, and the gesture lease
      // carries more than the grab point. Send only the two positions admitted
      // by the presentation command's strict wire contract.
      const position = screenPoint && { screenX: screenPoint.screenX, screenY: screenPoint.screenY };
      const offset = tabOffset && {
        x: tabOffset.x, y: tabOffset.y, width: tabOffset.width, height: tabOffset.height,
      };
      const result = await invoke<unknown>("present_editor_window", { nativeLabel, screenPoint: position, tabOffset: offset });
      if (typeof result !== "boolean") throw new Error("Invalid Workspace window presentation result");
      return result;
    },
    listen: (receive) => listen<unknown>("prisena:workspace-window-event", (event) => {
      receive(decodeWorkspaceWindowEvent(event.payload));
    }, { target: { kind: "WebviewWindow", label: ownerLabel } }),
  };
}
