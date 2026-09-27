import { invoke } from "@tauri-apps/api/core";
import type { WorkspaceWindowGeometry } from "../editorWindows";
import { validateWorkspaceWindowGeometry } from "../generated/wire/validators";
import { validateWire } from "./wire";

/**
 * One native geometry reading: its generated validator, then what its schema
 * cannot state — finite coordinates, positive extents and unique labels.
 */
export function decodeWorkspaceWindowGeometry(raw: unknown): WorkspaceWindowGeometry {
  return validateWire(raw, validateWorkspaceWindowGeometry, "Workspace window geometry", {
    check: (geometry) => {
      const finite = (value: number) => Number.isFinite(value);
      if (!finite(geometry.pointer.screenX) || !finite(geometry.pointer.screenY)) {
        throw new Error("Invalid Workspace window coordinate");
      }
      const labels = new Set<string>();
      for (const window of geometry.windows) {
        if (labels.has(window.nativeLabel)) throw new Error("Invalid Workspace window identity");
        labels.add(window.nativeLabel);
        if (![window.screenX, window.screenY, window.outerWidth, window.outerHeight].every(finite)) {
          throw new Error("Invalid Workspace window coordinate");
        }
        if (window.outerWidth <= 0 || window.outerHeight <= 0) throw new Error("Invalid Workspace window extent");
      }
    },
  });
}

/** Always invoked in the Workspace owner's realm; the native caller owns its list. */
export async function readWorkspaceWindowGeometry(): Promise<WorkspaceWindowGeometry> {
  return decodeWorkspaceWindowGeometry(await invoke<unknown>("get_workspace_window_geometry"));
}
