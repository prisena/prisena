import { invoke } from "@tauri-apps/api/core";
import type { WorkspaceWindowGeometry } from "../editorWindows";

function object(value: unknown): Record<string, unknown> {
  if (value === null || typeof value !== "object" || Array.isArray(value)) throw new Error("Invalid Workspace window geometry");
  return value as Record<string, unknown>;
}

function coordinate(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) throw new Error("Invalid Workspace window coordinate");
  return value;
}

export function decodeWorkspaceWindowGeometry(raw: unknown): WorkspaceWindowGeometry {
  const value = object(raw);
  const pointer = object(value.pointer);
  if (typeof value.ownerNativeLabel !== "string" || !value.ownerNativeLabel
    || typeof pointer.primaryButtonDown !== "boolean") throw new Error("Invalid Workspace window owner or pointer");
  if (!Array.isArray(value.windows)) throw new Error("Invalid Workspace window list");
  const labels = new Set<string>();
  return {
    ownerNativeLabel: value.ownerNativeLabel,
    pointer: { screenX: coordinate(pointer.screenX), screenY: coordinate(pointer.screenY), primaryButtonDown: pointer.primaryButtonDown },
    windows: value.windows.map((rawWindow: unknown) => {
      const window = object(rawWindow);
      if (typeof window.nativeLabel !== "string" || !window.nativeLabel || labels.has(window.nativeLabel)) throw new Error("Invalid Workspace window identity");
      labels.add(window.nativeLabel);
      const outerWidth = coordinate(window.outerWidth);
      const outerHeight = coordinate(window.outerHeight);
      if (outerWidth <= 0 || outerHeight <= 0) throw new Error("Invalid Workspace window extent");
      return { nativeLabel: window.nativeLabel, screenX: coordinate(window.screenX), screenY: coordinate(window.screenY), outerWidth, outerHeight };
    }),
  };
}

/** Always invoked in the Workspace owner's realm; the native caller owns its list. */
export async function readWorkspaceWindowGeometry(): Promise<WorkspaceWindowGeometry> {
  return decodeWorkspaceWindowGeometry(await invoke<unknown>("get_workspace_window_geometry"));
}
