import { useEffect, useRef, useState, type Dispatch, type SetStateAction } from "react";
import { useI18n } from "../../i18n";
import type { WorkspaceRootBinding, StorageBrowserOpenOptions } from "../../types";
import type { WorkspaceEntryDragPayload } from "../workbench/DocumentTabSplitDrag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { cx } from "../../shared/classNames";
import { copyTextToClipboard } from "../../shared/clipboard";
import { useContextMenu } from "../overlays/ContextMenu";
import { elementContextMenuAnchor, isContextMenuKey, keepsNativeContextMenu,
  pointerContextMenuAnchor, type ContextMenuAnchor } from "../overlays/contextMenuModel";
import { explorerRootContextMenuEntries } from "./explorerContextMenu";
import type { BrowserOpenSelection } from "../../generated/wire/types";
import { STORAGE_BROWSER_ROOT, useStorageBrowser, type StorageBrowserHandle } from "../../workbench/useStorageBrowser";
import { storageBrowserPreviewPort } from "../../workbench/storageBrowserMock";
import { nativeStorageBrowserPort } from "../../api/nativeInspectorApi";
import { isTauri } from "../../api";
import { StorageBrowserRootSection } from "./StorageBrowserTree";

interface WorkspaceExplorerProps {
  contentOnly?: boolean;
  presentation: WorkspaceExplorerPresentation;
  root: WorkspaceRootBinding | null;
  rootSelectionInFlight: boolean;
  onAddRoot(): Promise<void>;
  onRemoveRoot(rootId: string): Promise<boolean>;
  onEntryDragStart(payload: WorkspaceEntryDragPayload): void;
  onEntryDragEnd(): void;
  onOpenConnection?(): void;
  onOpenStorageSelection?(selection: BrowserOpenSelection, options?: StorageBrowserOpenOptions): void;
  onShowConnections?(): void;
}

/** Browser leases and tree presentation survive Dock moves. */
export interface WorkspaceExplorerPresentation {
  readonly rootExpanded: boolean;
  readonly announcement: string;
  readonly scrollTop: number;
  readonly activeRowKey: string | null;
  readonly setRootExpanded: Dispatch<SetStateAction<boolean>>;
  readonly setAnnouncement: Dispatch<SetStateAction<string>>;
  readonly setScrollTop: Dispatch<SetStateAction<number>>;
  readonly setActiveRowKey: Dispatch<SetStateAction<string | null>>;
  readonly storageBrowser: StorageBrowserHandle | null;
}
export function useWorkspaceExplorerPresentation(rootId: string | null): WorkspaceExplorerPresentation {
  const [browserPort] = useState(() => isTauri() ? nativeStorageBrowserPort() : storageBrowserPreviewPort());
  const storageBrowser = useStorageBrowser(browserPort, rootId);
  const [rootExpanded, setRootExpanded] = useState(true);
  const [announcement, setAnnouncement] = useState("");
  const [scrollTop, setScrollTop] = useState(0);
  const [activeRowKey, setActiveRowKey] = useState<string | null>(null);
  useEffect(() => {
    setRootExpanded(true);
    setScrollTop(0);
    setActiveRowKey(null);
  }, [rootId]);
  return { rootExpanded, announcement, scrollTop, activeRowKey, setRootExpanded,
    setAnnouncement, setScrollTop, setActiveRowKey, storageBrowser };
}

export function WorkspaceExplorer({ contentOnly = false, presentation, root,
  rootSelectionInFlight, onAddRoot, onRemoveRoot, onEntryDragStart, onEntryDragEnd,
  onOpenConnection, onOpenStorageSelection, onShowConnections }: WorkspaceExplorerProps) {
  const { t } = useI18n();
  const showContextMenu = useContextMenu();
  const explorerRef = useRef<HTMLElement>(null);
  const { rootExpanded, announcement, setRootExpanded, setAnnouncement, storageBrowser } = presentation;
  const refreshRoot = () => {
    if (!root) return;
    setAnnouncement(t("explorer.rootRefreshing", { name: root.displayName }));
    storageBrowser?.refresh(STORAGE_BROWSER_ROOT);
  };
  const removeRoot = async (target: WorkspaceRootBinding) => {
    const removed = await onRemoveRoot(target.rootId);
    setAnnouncement(t(removed ? "explorer.rootRemoved" : "explorer.rootRemoveFailed", { name: target.displayName }));
    if (removed) window.requestAnimationFrame(() => document.getElementById("workspace-open-folder-button")?.focus());
  };
  const openRootContextMenu = (anchor: ContextMenuAnchor, selectFirst: boolean) => {
    const focused = document.activeElement;
    showContextMenu({ anchor, selectFirst,
      label: t("contextMenu.explorerAria", { name: root?.displayName ?? t("explorer.title") }),
      returnFocusTo: () => focused?.isConnected ? focused : explorerRef.current?.querySelector("button") ?? document.getElementById("workspace-open-folder-button"),
      entries: explorerRootContextMenuEntries({ root, rootSelectionInFlight, canCollapse: rootExpanded,
        onAddRoot: () => { void onAddRoot(); },
        onOpenConnection: onOpenConnection ? () => window.setTimeout(onOpenConnection, 0) : undefined,
        onRefresh: refreshRoot, onCollapseAll: () => setRootExpanded(false),
        onRemoveRoot: () => { if (root) void removeRoot(root); }, copyText: copyTextToClipboard, t }),
    });
  };
  return (
    <aside ref={explorerRef} className={cx("workspace-explorer", contentOnly && "is-content-only")}
      aria-label={t("explorer.ariaLabel")}
      onContextMenu={(event) => {
        if (keepsNativeContextMenu(event.target)) return;
        event.preventDefault(); event.stopPropagation(); openRootContextMenu(pointerContextMenuAnchor(event), false);
      }}
      onKeyDown={(event) => {
        if (!isContextMenuKey(event) || !(event.target instanceof Element) || keepsNativeContextMenu(event.target)) return;
        event.preventDefault(); event.stopPropagation(); openRootContextMenu(elementContextMenuAnchor(event.target), true);
      }}>
      {!contentOnly && <header className="workspace-explorer__heading">
        <div><span>{t("explorer.kicker")}</span><strong>{t("explorer.title")}</strong></div>
        <button id="workspace-open-folder-button" type="button" aria-label={t("explorer.openFolder")}
          title={root ? t("explorer.openAnotherFolderHelp") : t("explorer.openFolder")}
          disabled={rootSelectionInFlight} onClick={() => void onAddRoot()}><ExplorerIcon name="folderOpen" /></button>
      </header>}
      <div className="workspace-explorer__roots">
        {root && storageBrowser ? <StorageBrowserRootSection root={root} browser={storageBrowser} presentation={presentation}
          expanded={rootExpanded} onToggle={() => setRootExpanded((current) => !current)} onRemove={() => void removeRoot(root)}
          onOpenSelection={onOpenStorageSelection} onEntryDragStart={onEntryDragStart} onEntryDragEnd={onEntryDragEnd}
          onShowConnections={onShowConnections} />
          : <WorkspaceExplorerWelcomePane rootSelectionInFlight={rootSelectionInFlight} onAddRoot={onAddRoot} onOpenConnection={onOpenConnection} />}
      </div>
      <span className="visually-hidden" aria-live="polite">{announcement}</span>
    </aside>
  );
}

/**
 * With no Root bound the Explorer is still a pane, not a notice: a collapsible
 * 28px header at the Root's own grammar (`EmptyView.NAME`, `paneview.css`)
 * over upstream's `welcome-view-content` column — left-aligned paragraphs at
 * full width and full-width primary actions capped at 300px (`views.css`,
 * `button.css`). Its disclosure is local: there is no Root to remember it for.
 */
function WorkspaceExplorerWelcomePane({
  rootSelectionInFlight,
  onAddRoot,
  onOpenConnection,
}: {
  rootSelectionInFlight: boolean;
  onAddRoot(): Promise<void>;
  onOpenConnection?(): void;
}) {
  const { t } = useI18n();
  const [expanded, setExpanded] = useState(true);

  return (
    <section className="workspace-explorer-root workspace-explorer__welcome-pane">
      <header>
        <button
          type="button"
          className="workspace-explorer-root__toggle"
          aria-expanded={expanded}
          onClick={() => setExpanded((current) => !current)}
        >
          <ExplorerIcon name={expanded ? "chevronDown" : "chevronRight"} />
          <span>
            <strong>{t("explorer.emptyTitle")}</strong>
          </span>
        </button>
      </header>
      {expanded && (
        <div className="workspace-explorer__welcome">
          <p>{t("explorer.emptyLead")}</p>
          <div className="workspace-explorer__welcome-actions">
            <button
              type="button"
              className="workspace-explorer__welcome-button"
              disabled={rootSelectionInFlight}
              onClick={() => void onAddRoot()}
            >
              {t("explorer.openFolder")}
            </button>
          </div>
          {/* The buttons say what they open (ADR-0175). */}
          {onOpenConnection && (
            <>
              <div className="workspace-explorer__welcome-actions">
                <button
                  type="button"
                  className="workspace-explorer__welcome-button"
                  disabled={rootSelectionInFlight}
                  title={t("storageBrowser.copy.openConnectionHelp")}
                  // The Quick Pick is an overlay: opening it from inside this
                  // click would hand it a focus target that is about to move.
                  // Deferring one turn lets this activation settle first.
                  onClick={() => window.setTimeout(onOpenConnection, 0)}
                >
                  {t("explorer.openFromConnection")}
                </button>
              </div>
            </>
          )}
        </div>
      )}
    </section>
  );
}

type ExplorerIconName = "chevronDown" | "chevronRight" | "folderOpen";
function ExplorerIcon({ name }: { name: ExplorerIconName }) {
  return <WorkbenchIcon name={name === "chevronRight" ? "chevron" : name} />;
}
