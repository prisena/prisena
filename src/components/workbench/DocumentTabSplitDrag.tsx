import type {
  DragEvent as ReactDragEvent,
  ReactNode,
} from "react";
import type { InspectorWorkspaceActions, PaneId, StorageBrowserOpenOptions, WorkspaceEntryActivationOptions } from "../../types";
import type { BrowserOpenSelection } from "../../generated/wire/types";
import { cx } from "../../shared/classNames";

const DOCUMENT_TAB_MIME = "application/x-prisena-inspection-tab";
const WORKSPACE_ENTRY_MIME = "application/x-prisena-workspace-entry";

export interface DocumentTabDragPayload {
  sessionId: string;
  sourcePaneId: PaneId;
}

export interface WorkspaceEntryDragPayload {
  rootId: string;
  entryId: string;
  /** A Browser view reference is an intention, never a legacy Entry grant. */
  storageOpen?: { selection: BrowserOpenSelection; options: StorageBrowserOpenOptions };
}

/** Every Pane drop uses the same source-admission seam as the row gesture. */
export function openDroppedWorkspaceEntry(
  payload: WorkspaceEntryDragPayload,
  actions: Pick<InspectorWorkspaceActions, "activateWorkspaceEntry" | "activateBrowserSelection">,
  options: WorkspaceEntryActivationOptions,
): Promise<void> | undefined {
  if (payload.storageOpen) return actions.activateBrowserSelection?.(payload.storageOpen.selection, {
    ...payload.storageOpen.options, targetPaneId: options.targetPaneId, openToSide: options.openToSide,
  });
  return actions.activateWorkspaceEntry(payload.rootId, payload.entryId, options);
}

export function beginDocumentTabDrag(
  event: ReactDragEvent<HTMLElement>,
  payload: DocumentTabDragPayload,
) {
  event.dataTransfer.effectAllowed = "move";
  event.dataTransfer.setData(DOCUMENT_TAB_MIME, JSON.stringify(payload));
  event.dataTransfer.setData("text/plain", payload.sessionId);
}

export function readDocumentTabDrag(
  event: ReactDragEvent<HTMLElement>,
): DocumentTabDragPayload | null {
  const encoded = event.dataTransfer.getData(DOCUMENT_TAB_MIME);
  if (!encoded) return null;
  try {
    const candidate: unknown = JSON.parse(encoded);
    if (!candidate || typeof candidate !== "object") return null;
    const value = candidate as Record<string, unknown>;
    if (typeof value.sessionId !== "string" || typeof value.sourcePaneId !== "string") {
      return null;
    }
    return {
      sessionId: value.sessionId,
      sourcePaneId: value.sourcePaneId,
    };
  } catch {
    return null;
  }
}

export function beginWorkspaceEntryDrag(
  event: ReactDragEvent<HTMLElement>,
  payload: WorkspaceEntryDragPayload,
) {
  event.dataTransfer.effectAllowed = "copy";
  // The typed Browser intention stays in the drag projection in this Window.
  event.dataTransfer.setData(WORKSPACE_ENTRY_MIME, JSON.stringify({ rootId: payload.rootId, entryId: payload.entryId }));
}

export function readWorkspaceEntryDrag(
  event: ReactDragEvent<HTMLElement>,
): WorkspaceEntryDragPayload | null {
  const encoded = event.dataTransfer.getData(WORKSPACE_ENTRY_MIME);
  if (!encoded) return null;
  try {
    const candidate: unknown = JSON.parse(encoded);
    if (!candidate || typeof candidate !== "object") return null;
    const value = candidate as Record<string, unknown>;
    if (typeof value.rootId !== "string" || typeof value.entryId !== "string") {
      return null;
    }
    return { rootId: value.rootId, entryId: value.entryId };
  } catch {
    return null;
  }
}

export function DocumentTabDropTarget({
  label,
  active,
  children,
  onDropTab,
  onDropWorkspaceEntry,
  draggingEntry,
  onActiveChange,
}: {
  label: string;
  active: boolean;
  children?: ReactNode;
  onDropTab?(payload: DocumentTabDragPayload): void;
  onDropWorkspaceEntry?(payload: WorkspaceEntryDragPayload): void;
  draggingEntry?: WorkspaceEntryDragPayload | null;
  onActiveChange(active: boolean): void;
}) {
  const accepts = (types: readonly string[]) => (
    Boolean(onDropTab && types.includes(DOCUMENT_TAB_MIME))
    || Boolean(onDropWorkspaceEntry && types.includes(WORKSPACE_ENTRY_MIME))
  );

  return (
    <div
      className={cx("document-tab-drop-target", active && "is-active")}
      data-document-tab-drop-target="true"
      aria-label={label}
      onDragEnter={(event) => {
        if (!accepts(event.dataTransfer.types)) return;
        event.preventDefault();
        onActiveChange(true);
      }}
      onDragOver={(event) => {
        if (!accepts(event.dataTransfer.types)) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = event.dataTransfer.types.includes(
          WORKSPACE_ENTRY_MIME,
        ) ? "copy" : "move";
      }}
      onDragLeave={(event) => {
        if (event.currentTarget.contains(event.relatedTarget as Node | null)) return;
        onActiveChange(false);
      }}
      onDrop={(event) => {
        if (!accepts(event.dataTransfer.types)) return;
        event.preventDefault();
        onActiveChange(false);
        const payload = readDocumentTabDrag(event);
        if (payload && onDropTab) {
          onDropTab(payload);
          return;
        }
        const workspaceEntry = readWorkspaceEntryDrag(event);
        if (workspaceEntry) onDropWorkspaceEntry?.(draggingEntry?.rootId === workspaceEntry.rootId
          && draggingEntry.entryId === workspaceEntry.entryId ? draggingEntry : workspaceEntry);
      }}
    >
      {children}
    </div>
  );
}
