import { measureUiAction } from "../../performance/uiActionPerformance";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type RefObject,
} from "react";
import { useI18n } from "../../i18n";
import { centredRevealScrollTop } from "../../shared/revealScroll";
import { useObservedSize } from "../../shared/useObservedSize";
import type {
  PaneId,
  WorkspaceEntryBinding,
  WorkspaceRootBinding,
  WorkspaceEntryActivationOptions,
  StorageBrowserOpenOptions,
} from "../../types";
import {
  beginWorkspaceEntryDrag,
  type WorkspaceEntryDragPayload,
} from "../workbench/DocumentTabSplitDrag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { formatIcon } from "../primitives/targetKindIcon";
import { cx } from "../../shared/classNames";
import { copyTextToClipboard } from "../../shared/clipboard";
import { useContextMenu } from "../overlays/ContextMenu";
import {
  elementContextMenuAnchor, isContextMenuKey, keepsNativeContextMenu,
  pointerContextMenuAnchor, type ContextMenuAnchor,
} from "../overlays/contextMenuModel";
import {
  entryFullPath, explorerEntryIsTarget, explorerEntryContextMenuEntries,
  explorerRootContextMenuEntries,
} from "./explorerContextMenu";
import {
  explorerDisclosureKey, explorerEntryRowKey, planExplorerReveal,
} from "./explorerReveal";
import type { BrowserOpenSelection } from "../../generated/wire/types";
import {
  STORAGE_BROWSER_ROOT, useStorageBrowser, type StorageBrowserHandle,
} from "../../workbench/useStorageBrowser";
import { storageBrowserPreviewPort } from "../../workbench/storageBrowserMock";
import { nativeStorageBrowserEnabled, nativeStorageBrowserPort, subscribeNativeBrowserMode } from "../../api/nativeInspectorApi";
import type { StorageBrowserPort } from "../../workbench/storageBrowserCommands";
import { StorageBrowserRootSection } from "./StorageBrowserTree";
import { rootKindLabel } from "./storageBrowserRows";

type EntryOpenMode = "focusOrOpen" | "fresh";
type ActivateExplorerEntry = (
  entryId: string, mode: EntryOpenMode, openToSide?: boolean, query?: "selectAll",
) => void;

interface WorkspaceExplorerProps {
  /** A Dock View frame can own the title and actions while this component
   * retains only the discovery tree and its local disclosure state. */
  contentOnly?: boolean;
  presentation: WorkspaceExplorerPresentation;
  /** One Root at a time; opening a folder replaces whichever one is open. */
  root: WorkspaceRootBinding | null;
  activePaneId: PaneId;
  rootSelectionInFlight: boolean;
  queryBusy: boolean;
  /** The source path of every open Tab, across every Pane. */
  openSourcePaths: ReadonlySet<string>;
  /** The source of the active Pane's active Tab, which the tree selects and reveals. */
  activeSource: ExplorerActiveSource | null;
  onAddRoot(): Promise<void>;
  onLoadEntries(
    rootId: string,
    parentEntryId?: string,
    cursor?: string,
  ): Promise<void>;
  onActivateEntry(
    rootId: string,
    entryId: string,
    options: WorkspaceEntryActivationOptions,
  ): Promise<void>;
  onRemoveRoot(rootId: string): Promise<boolean>;
  onEntryDragStart(payload: WorkspaceEntryDragPayload): void;
  onEntryDragEnd(): void;
  /**
   * Opens the Connection Quick Pick — the same command the Explorer heading
   * and the Welcome page issue. A bare render without it simply omits the
   * welcome pane's Connection paragraph and its action.
   */
  onOpenConnection?(): void;
  /**
   * Where a Storage Browser row's activation hands its Open intention: the
   * separate source-admission path WP7/WP-H3 wires. Without it, the
   * projection's file rows are shown but not activatable.
   */
  onOpenStorageSelection?(selection: BrowserOpenSelection, options?: StorageBrowserOpenOptions): void;
  /**
   * Shows this Window's Connections view: a Storage Browser fact that a
   * locked credential vault stops offers it, as the place to unlock.
   */
  onShowConnections?(): void;
}

/**
 * The active editor's source as the Explorer follows it (Code-OSS
 * `explorer.autoReveal`): its row is the one the tree selects, and a new
 * `revealKey` — another Tab, or another Pane made active — reveals it again.
 */
export interface ExplorerActiveSource {
  readonly path: string;
  readonly revealKey: string;
}

export interface WorkspaceExplorerPresentation {
  readonly rootExpanded: boolean;
  /**
   * Disclosed directories, keyed by the chain of display paths that reaches
   * them rather than by Entry reference. A re-listing mints fresh Entry
   * references for the same paths, so a reference-keyed set would silently
   * collapse the whole tree on every refresh.
   */
  readonly expandedPaths: ReadonlySet<string>;
  readonly announcement: string;
  readonly scrollTop: number;
  readonly activeRowKey: string | null;
  /** The active source this tree last revealed, or stopped revealing. */
  readonly revealedKey: string | null;
  /** A revealed row still to be scrolled to and selected once the tree has layout. */
  readonly revealRowKey: string | null;
  readonly setRootExpanded: Dispatch<SetStateAction<boolean>>;
  readonly setExpandedPaths: Dispatch<SetStateAction<ReadonlySet<string>>>;
  readonly setAnnouncement: Dispatch<SetStateAction<string>>;
  readonly setScrollTop: Dispatch<SetStateAction<number>>;
  readonly setActiveRowKey: Dispatch<SetStateAction<string | null>>;
  readonly setRevealedKey: Dispatch<SetStateAction<string | null>>;
  readonly setRevealRowKey: Dispatch<SetStateAction<string | null>>;
  /**
   * The Root's Storage Browser projection (ADR-0235), when this document has
   * a Storage Browser port. Only the Browser Mock's `?storageBrowser=mock`
   * preview supplies one until WP7 wires native; otherwise it is `null` and
   * the Explorer lists the Root through its current Workspace Root path.
   * Held here, above the Dock host, so its leases, expansion, focus and
   * selection survive the View moving.
   */
  readonly storageBrowser: StorageBrowserHandle | null;
}

/**
 * Keeps the discovery tree's ephemeral disclosure, scroll, roving-focus and
 * reveal state above the Dock host, so moving or responsively suppressing its
 * View does not reset the tree or reveal the same source twice.
 */
export function useWorkspaceExplorerPresentation(
  rootId: string | null,
): WorkspaceExplorerPresentation {
  const [browserPort, setBrowserPort] = useState<StorageBrowserPort | null>(storageBrowserPreviewPort);
  useEffect(() => {
    let current = true;
    const stop = subscribeNativeBrowserMode((enabled) => {
      if (current) setBrowserPort(enabled ? nativeStorageBrowserPort() : null);
    });
    void nativeStorageBrowserEnabled().then((enabled) => {
      if (current && enabled) setBrowserPort(nativeStorageBrowserPort());
    }).catch(() => { /* Workspace source synchronization reports transport failure. */ });
    return () => { current = false; stop(); };
  }, []);
  const storageBrowser = useStorageBrowser(browserPort, rootId);
  const [rootExpanded, setRootExpanded] = useState(true);
  const [expandedPaths, setExpandedPaths] = useState<
    ReadonlySet<string>
  >(() => new Set());
  const [announcement, setAnnouncement] = useState("");
  const [scrollTop, setScrollTop] = useState(0);
  const [activeRowKey, setActiveRowKey] = useState<string | null>(null);
  const [revealedKey, setRevealedKey] = useState<string | null>(null);
  const [revealRowKey, setRevealRowKey] = useState<string | null>(null);

  useEffect(() => {
    setRootExpanded(true);
    setExpandedPaths((current) => (current.size === 0 ? current : new Set()));
    setScrollTop(0);
    setActiveRowKey(null);
    // Another Root is another tree: the active source is revealed in it anew.
    setRevealedKey(null);
    setRevealRowKey(null);
  }, [rootId]);

  return {
    rootExpanded,
    expandedPaths,
    announcement,
    scrollTop,
    activeRowKey,
    revealedKey,
    revealRowKey,
    setRootExpanded,
    setExpandedPaths,
    setAnnouncement,
    setScrollTop,
    setActiveRowKey,
    setRevealedKey,
    setRevealRowKey,
    storageBrowser,
  };
}

export function WorkspaceExplorer({
  contentOnly = false,
  presentation,
  root,
  activePaneId,
  rootSelectionInFlight,
  queryBusy,
  openSourcePaths,
  activeSource,
  onAddRoot,
  onLoadEntries,
  onActivateEntry,
  onRemoveRoot,
  onEntryDragStart,
  onEntryDragEnd,
  onOpenConnection,
  onOpenStorageSelection,
  onShowConnections,
}: WorkspaceExplorerProps) {
  const { t } = useI18n();
  const showContextMenu = useContextMenu();
  const explorerRef = useRef<HTMLElement>(null);
  const {
    rootExpanded,
    expandedPaths,
    announcement,
    revealedKey,
    revealRowKey,
    setRootExpanded,
    setExpandedPaths,
    setAnnouncement,
    setRevealedKey,
    setRevealRowKey,
    storageBrowser,
  } = presentation;
  // Changes when a hidden Explorer is shown again: Code-OSS reveals the
  // active file only into a visible tree, and so does this one.
  const { height: explorerHeight } = useObservedSize(explorerRef);
  const revealPending = activeSource !== null && revealedKey !== activeSource.revealKey;

  // The tree follows the active editor (Code-OSS `explorer.autoReveal`): its
  // source's directories open, an unlisted one listing its first page, and
  // once the row is listed the tree scrolls to it and selects it.
  useEffect(() => {
    // An editor with no source in between (a generation, an Open still
    // running) is a change too: coming back to the same Tab reveals it again.
    if (activeSource === null) {
      if (revealedKey !== null) setRevealedKey(null);
      return;
    }
    // The Storage Browser projection names rows by display ID, not path; it
    // has no path reveal until its Open path exists (WP7).
    if (!revealPending || !root || root.removing || storageBrowser) return;
    if ((explorerRef.current?.clientHeight ?? 0) === 0) return;
    const step = planExplorerReveal(root, activeSource.path);
    if (step.kind !== "outside") {
      if (!rootExpanded) setRootExpanded(true);
      if (step.expand.some((key) => !expandedPaths.has(key))) {
        setExpandedPaths((current) => withSetMembers(current, step.expand));
      }
    }
    // The listing it waits on re-runs this when it lands.
    if (step.kind === "waiting") return;
    setRevealRowKey(step.kind === "found" ? step.rowKey : null);
    setRevealedKey(activeSource.revealKey);
  }, [
    activeSource, expandedPaths, explorerHeight, revealPending, revealedKey, root, rootExpanded,
    setExpandedPaths, setRevealRowKey, setRevealedKey, setRootExpanded, storageBrowser,
  ]);

  // Whatever the reader does in the tree outranks a reveal still waiting on a
  // listing, so a late page never yanks the tree from under them.
  const interruptReveal = () => {
    if (revealPending) setRevealedKey(activeSource.revealKey);
    if (revealRowKey !== null) setRevealRowKey(null);
  };

  const toggleDirectory = (
    rootId: string,
    entry: WorkspaceEntryBinding,
    disclosureKey: string,
  ) => {
    const willOpen = !expandedPaths.has(disclosureKey);
    setExpandedPaths((current) => toggleSetMember(current, disclosureKey));
    if (willOpen && entry.children?.status === "idle") {
      void onLoadEntries(rootId, entry.entryId);
    }
  };

  const activate = (
    rootId: string,
    entryId: string,
    mode: EntryOpenMode,
    openToSide = false,
    query?: "selectAll",
  ) => {
    void onActivateEntry(rootId, entryId, {
      mode,
      targetPaneId: activePaneId,
      openToSide,
      ...(query ? { query } : {}),
    });
  };

  /**
   * A refresh re-reads the Root in place. Disclosure survives it because the
   * paths a reader opened are still the paths they want open; the tree
   * re-requests each disclosed path once the new listing lands.
   */
  const refreshRoot = (rootId: string, name: string) => {
    setAnnouncement(t("explorer.rootRefreshing", { name }));
    // The projection's refresh is a diagnostic re-observation of its Root.
    if (storageBrowser) storageBrowser.refresh(STORAGE_BROWSER_ROOT);
    else void onLoadEntries(rootId);
  };

  const removeRoot = async (target: WorkspaceRootBinding) => {
    const removed = await onRemoveRoot(target.rootId);
    if (!removed) {
      setAnnouncement(t("explorer.rootRemoveFailed", { name: target.displayName }));
      return;
    }
    setAnnouncement(t("explorer.rootRemoved", { name: target.displayName }));
    window.requestAnimationFrame(() => {
      document.getElementById("workspace-open-folder-button")?.focus();
    });
  };

  const openRootContextMenu = (anchor: ContextMenuAnchor, selectFirst: boolean) => {
    const focused = document.activeElement;
    showContextMenu({
      anchor, selectFirst,
      label: t("contextMenu.explorerAria", { name: root?.displayName ?? t("explorer.title") }),
      returnFocusTo: () => focused?.isConnected ? focused
        : explorerRef.current?.querySelector("button") ?? document.getElementById("workspace-open-folder-button"),
      entries: explorerRootContextMenuEntries({
        root, rootSelectionInFlight, canCollapse: rootExpanded || expandedPaths.size > 0,
        onAddRoot: () => { void onAddRoot(); },
        onOpenConnection: onOpenConnection ? () => window.setTimeout(onOpenConnection, 0) : undefined,
        onRefresh: () => { if (root) refreshRoot(root.rootId, root.displayName); },
        onCollapseAll: () => { setExpandedPaths(new Set()); setRootExpanded(false); },
        onRemoveRoot: () => { if (root) void removeRoot(root); },
        copyText: copyTextToClipboard, t,
      }),
    });
  };

  return (
    <aside
      ref={explorerRef}
      className={cx("workspace-explorer", contentOnly && "is-content-only")}
      aria-label={t("explorer.ariaLabel")}
      onPointerDownCapture={interruptReveal}
      onKeyDownCapture={interruptReveal}
      onWheelCapture={interruptReveal}
      onContextMenu={(event) => {
        if (keepsNativeContextMenu(event.target)) return;
        event.preventDefault();
        event.stopPropagation();
        openRootContextMenu(pointerContextMenuAnchor(event), false);
      }}
      onKeyDown={(event) => {
        if (!isContextMenuKey(event) || !(event.target instanceof Element)
          || keepsNativeContextMenu(event.target)) return;
        event.preventDefault();
        event.stopPropagation();
        openRootContextMenu(elementContextMenuAnchor(event.target), true);
      }}
    >
      {!contentOnly && (
        <header className="workspace-explorer__heading">
          <div>
            <span>{t("explorer.kicker")}</span>
            <strong>{t("explorer.title")}</strong>
          </div>
          <button
            id="workspace-open-folder-button"
            type="button"
            aria-label={t("explorer.openFolder")}
            title={root ? t("explorer.openAnotherFolderHelp") : t("explorer.openFolder")}
            disabled={rootSelectionInFlight}
            onClick={() => void onAddRoot()}
          >
            <ExplorerIcon name="folderOpen" />
          </button>
        </header>
      )}
      <div className="workspace-explorer__roots">
        {root && storageBrowser ? (
          <StorageBrowserRootSection
            root={root}
            browser={storageBrowser}
            presentation={presentation}
            expanded={rootExpanded}
            onToggle={() => setRootExpanded((current) => !current)}
            onRemove={() => void removeRoot(root)}
            onOpenSelection={onOpenStorageSelection}
            onEntryDragStart={onEntryDragStart}
            onEntryDragEnd={onEntryDragEnd}
            onShowConnections={onShowConnections}
          />
        ) : root ? (
          <WorkspaceRootSection
            root={root}
            queryBusy={queryBusy || rootSelectionInFlight}
            expanded={rootExpanded}
            presentation={presentation}
            openSourcePaths={openSourcePaths}
            activeSourcePath={activeSource?.path ?? null}
            onToggle={() => setRootExpanded((current) => !current)}
            onToggleDirectory={(entry, disclosureKey) => (
              toggleDirectory(root.rootId, entry, disclosureKey)
            )}
            onLoadEntries={onLoadEntries}
            onActivate={(entryId, mode, openToSide, query) => (
              activate(root.rootId, entryId, mode, openToSide, query)
            )}
            onRefresh={() => refreshRoot(root.rootId, root.displayName)}
            onRemove={() => void removeRoot(root)}
            onEntryDragStart={onEntryDragStart}
            onEntryDragEnd={onEntryDragEnd}
          />
        ) : (
          <WorkspaceExplorerWelcomePane
            rootSelectionInFlight={rootSelectionInFlight}
            onAddRoot={onAddRoot}
            onOpenConnection={onOpenConnection}
          />
        )}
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

function WorkspaceRootSection({
  root,
  queryBusy,
  expanded,
  presentation,
  openSourcePaths,
  activeSourcePath,
  onToggle,
  onToggleDirectory,
  onLoadEntries,
  onActivate,
  onRefresh,
  onRemove,
  onEntryDragStart,
  onEntryDragEnd,
}: {
  root: WorkspaceRootBinding;
  queryBusy: boolean;
  expanded: boolean;
  presentation: WorkspaceExplorerPresentation;
  openSourcePaths: ReadonlySet<string>;
  activeSourcePath: string | null;
  onToggle(): void;
  onToggleDirectory(entry: WorkspaceEntryBinding, disclosureKey: string): void;
  onLoadEntries(rootId: string, parentEntryId?: string, cursor?: string): Promise<void>;
  onActivate: ActivateExplorerEntry;
  onRefresh(): void;
  onRemove(): void;
  onEntryDragStart(payload: WorkspaceEntryDragPayload): void;
  onEntryDragEnd(): void;
}) {
  const { t } = useI18n();

  useEffect(() => {
    if (expanded && !root.removing && root.entries.status === "idle") {
      void onLoadEntries(root.rootId);
    }
  }, [expanded, onLoadEntries, root.entries.status, root.removing, root.rootId]);

  return (
    <section className="workspace-explorer-root" aria-busy={root.entries.status === "loading" || root.removing}>
      <header>
        <button
          type="button"
          className="workspace-explorer-root__toggle"
          aria-expanded={expanded}
          title={root.displayPath}
          onClick={onToggle}
        >
          <ExplorerIcon name={expanded ? "chevronDown" : "chevronRight"} />
          <ExplorerIcon name="folder" />
          {/* One line: the Root's own path is this control's title, and a pane
              header has room for the name alone. */}
          <span>
            <strong>{root.displayName}</strong>
          </span>
        </button>
        <span className="workspace-explorer-root__kind">{t(rootKindLabel(root))}</span>
        <div className="workspace-explorer-root__actions">
          <button
            type="button"
            aria-label={t("explorer.refreshRoot", { name: root.displayName })}
            title={t("explorer.refreshRoot", { name: root.displayName })}
            disabled={root.entries.status === "loading" || root.removing}
            onClick={onRefresh}
          >
            <ExplorerIcon name="refresh" />
          </button>
          <button
            type="button"
            aria-label={t("explorer.removeRoot", { name: root.displayName })}
            title={t("explorer.removeRootHelp")}
            disabled={root.removing}
            onClick={onRemove}
          >
            <ExplorerIcon name="close" />
          </button>
        </div>
      </header>
      {expanded && (
        <div className="workspace-explorer-root__contents">
          <VirtualizedExplorerTree
            rootId={root.rootId}
            rootDisplayPath={root.displayPath}
            entries={root.entries.items}
            rootCollection={root.entries}
            presentation={presentation}
            rootRemoving={root.removing}
            queryBusy={queryBusy}
            openSourcePaths={openSourcePaths}
            activeSourcePath={activeSourcePath}
            // The Root's own row is depth 0; its direct children start one
            // level in, so they read as nested under it rather than flush
            // with it.
            depth={1}
            onToggleDirectory={onToggleDirectory}
            onLoadEntries={onLoadEntries}
            onActivate={onActivate}
            onEntryDragStart={onEntryDragStart}
            onEntryDragEnd={onEntryDragEnd}
          />
        </div>
      )}
    </section>
  );
}

const EXPLORER_ENTRY_ROW_HEIGHT = 22;
const EXPLORER_STATE_ROW_HEIGHT = 22;
const EXPLORER_ERROR_ROW_HEIGHT = 52;
const EXPLORER_OVERSCAN_PX = 224;
/**
 * What a row reserves to the right of its measured label: the recognition
 * slot, a target badge, the open-elsewhere dot, and the row's own padding.
 * Reserving a little too much only lengthens the scroll range; reserving too
 * little would leave a name unreachable, which is the failure that matters.
 */
const EXPLORER_ROW_TRAILING_RESERVE_PX = 76;

type ExplorerCollection = WorkspaceRootBinding["entries"];

type ExplorerStateRowKind =
  | "loading"
  | "refreshing"
  | "empty"
  | "loadMore"
  | "truncated"
  | "error";

type FlatExplorerRow =
  | {
      kind: "entry";
      key: string;
      entry: WorkspaceEntryBinding;
      /** Identifies this row across re-listings, which mint fresh Entry ids. */
      disclosureKey: string;
      depth: number;
      height: number;
      posInSet: number;
      setSize: number;
    }
  | {
      kind: ExplorerStateRowKind;
      key: string;
      depth: number;
      height: number;
      parentEntryId?: string;
      cursor?: string;
      error?: string | null;
      busy?: boolean;
      loaded?: number;
    };

function VirtualizedExplorerTree({
  rootId,
  rootDisplayPath,
  entries,
  rootCollection,
  presentation,
  rootRemoving,
  queryBusy,
  openSourcePaths,
  activeSourcePath,
  depth = 0,
  onToggleDirectory,
  onLoadEntries,
  onActivate,
  onEntryDragStart,
  onEntryDragEnd,
}: {
  rootId: string;
  rootDisplayPath: string;
  entries: WorkspaceEntryBinding[];
  rootCollection: ExplorerCollection;
  presentation: WorkspaceExplorerPresentation;
  rootRemoving: boolean;
  queryBusy: boolean;
  openSourcePaths: ReadonlySet<string>;
  activeSourcePath: string | null;
  depth?: number;
  onToggleDirectory(entry: WorkspaceEntryBinding, disclosureKey: string): void;
  onLoadEntries(rootId: string, parentEntryId?: string, cursor?: string): Promise<void>;
  onActivate: ActivateExplorerEntry;
  onEntryDragStart(payload: WorkspaceEntryDragPayload): void;
  onEntryDragEnd(): void;
}) {
  const { t } = useI18n();
  const showContextMenu = useContextMenu();
  const {
    expandedPaths,
    scrollTop,
    activeRowKey,
    revealRowKey,
    setScrollTop,
    setActiveRowKey,
    setRevealRowKey,
  } = presentation;
  const viewportRef = useRef<HTMLDivElement>(null);
  const { height: viewportHeight } = useObservedSize(viewportRef);
  const { rows, pendingDisclosures } = useMemo(
    () => flattenExplorerRows({
      entries,
      rootCollection,
      expandedPaths,
      depth,
    }),
    [depth, entries, expandedPaths, rootCollection],
  );
  const geometry = useMemo(() => explorerRowGeometry(rows), [rows]);
  // A Root refresh replaces the generation every visible Entry reference
  // belongs to. The listing stays readable while it runs, but acting on a row
  // would ask the native side about an Entry it has already forgotten.
  const stale = rootCollection.status === "loading" && rootCollection.items.length > 0;
  const activeIndex = activeRowKey === null
    ? -1
    : rows.findIndex((row) => row.key === activeRowKey);
  const start = lowerBoundExplorerOffset(
    geometry.offsets,
    Math.max(0, scrollTop - EXPLORER_OVERSCAN_PX),
  );
  const end = Math.min(
    rows.length,
    lowerBoundExplorerOffset(
      geometry.offsets,
      scrollTop + viewportHeight + EXPLORER_OVERSCAN_PX,
    ) + 1,
  );
  const visibleIndexes = useMemo(() => {
    const indexes = Array.from(
      { length: Math.max(0, end - start) },
      (_, index) => start + index,
    );
    // Preserve the roving-focus owner even when pointer scrolling carries it
    // outside the overscan window. At most one extra DOM row stays mounted.
    if (activeIndex >= 0 && (activeIndex < start || activeIndex >= end)) {
      indexes.push(activeIndex);
      indexes.sort((left, right) => left - right);
    }
    return indexes;
  }, [activeIndex, end, start]);
  const contentWidth = useMeasuredExplorerContentWidth(
    viewportRef,
    rootId,
    visibleIndexes,
    rows,
    viewportHeight,
  );

  // The Dock host resets a frame's scroll when it hides or moves it, but the
  // reader's place in the listing is retained above it. Give it back whenever
  // the element has lost it.
  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport || scrollTop === 0 || viewport.scrollTop !== 0) return;
    viewport.scrollTop = scrollTop;
  });

  // A path disclosed before a re-listing is still disclosed after it, but the
  // re-listed directory arrives unread. Asking for it here is what makes a
  // refresh keep the shape the reader had, instead of collapsing to the Root.
  // A reveal opening an unlisted directory is listed the same way.
  useEffect(() => {
    for (const parentEntryId of pendingDisclosures) {
      void onLoadEntries(rootId, parentEntryId);
    }
  }, [onLoadEntries, pendingDisclosures, rootId]);

  // A revealed source's row: scrolled to the middle of the viewport unless it
  // is already wholly in view, and made the roving owner without taking DOM
  // focus from wherever the reader is. A tree without layout keeps the
  // request until it has some.
  useLayoutEffect(() => {
    if (revealRowKey === null) return;
    const index = rows.findIndex((row) => row.key === revealRowKey);
    if (index < 0) {
      setRevealRowKey(null);
      return;
    }
    const viewport = viewportRef.current;
    if (!viewport || viewport.clientHeight === 0) return;
    const top = centredRevealScrollTop(
      { top: geometry.offsets[index], height: rows[index].height },
      { scrollTop: viewport.scrollTop, height: viewport.clientHeight },
    );
    if (top !== null) {
      viewport.scrollTop = top;
      setScrollTop(viewport.scrollTop);
    }
    setActiveRowKey(revealRowKey);
    setRevealRowKey(null);
  }, [
    geometry, revealRowKey, rows, setActiveRowKey, setRevealRowKey, setScrollTop,
    viewportHeight,
  ]);

  // Where the roving owner last sat, and whether the reader was there. A row
  // that disappears under a keyboard user takes DOM focus to the document with
  // no blur to observe, so both have to be remembered to give it back.
  const lastFocusedIndexRef = useRef(0);
  const focusWithinRef = useRef(false);
  if (activeIndex >= 0) lastFocusedIndexRef.current = activeIndex;

  useEffect(() => {
    if (rows.length === 0) {
      setActiveRowKey(null);
      return;
    }
    if (activeIndex >= 0 && isFocusableExplorerRow(rows[activeIndex])) return;
    // The owner's row is gone — a final page removed its Load more, or a retry
    // resolved its error. Hand the roving focus to the nearest surviving row
    // rather than teleporting the reader back to the top of the tree.
    const previous = Math.min(lastFocusedIndexRef.current, rows.length - 1);
    const backwards = findFocusableExplorerRow(rows, previous, -1);
    const recovered = backwards >= 0
      ? backwards
      : findFocusableExplorerRow(rows, previous, 1);
    // Nothing left to hand it to: the reader is standing on the document
    // now, and this tree has no further claim on where they go next.
    if (recovered < 0) focusWithinRef.current = false;
    setActiveRowKey(recovered >= 0 ? rows[recovered].key : null);
  }, [activeIndex, rows, setActiveRowKey]);

  // DOM focus follows the roving owner wherever it lands, whether a key moved
  // it or a vanished row handed it on. The owner's row is always mounted — the
  // visible window keeps it — so it can be reached the moment it commits.
  // A key press leaves focus on the row it came from; only a row that was
  // removed under the reader leaves nothing to ask, which is what the flag
  // remembers.
  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport || activeIndex < 0) return;
    // The remembered flag only speaks for focus the document itself has lost.
    // Wherever the reader has actually gone since, they went there on purpose.
    const orphaned = document.activeElement === null
      || document.activeElement === document.body;
    if (!viewport.contains(document.activeElement)
      && !(focusWithinRef.current && orphaned)) return;
    const target = viewport.querySelector<HTMLElement>(
      `[data-explorer-row-index="${activeIndex}"]`,
    );
    if (!target || target === document.activeElement) return;
    target.focus({ preventScroll: true });
  }, [activeIndex]);

  const moveFocus = (requestedIndex: number, direction: -1 | 1) => {
    // Scanning back the other way matters at the ends: a listing that finishes
    // with an empty or capped notice has no focusable row past it, and End or
    // PageDown would otherwise be a dead key.
    const nextIndex = findFocusableExplorerRow(rows, requestedIndex, direction) >= 0
      ? findFocusableExplorerRow(rows, requestedIndex, direction)
      : findFocusableExplorerRow(rows, requestedIndex, direction === 1 ? -1 : 1);
    if (nextIndex < 0) return;
    const row = rows[nextIndex];
    setActiveRowKey(row.key);
    const viewport = viewportRef.current;
    if (viewport) {
      const top = geometry.offsets[nextIndex];
      const bottom = top + row.height;
      if (top < viewport.scrollTop) viewport.scrollTop = top;
      else if (bottom > viewport.scrollTop + viewport.clientHeight) {
        viewport.scrollTop = Math.max(0, bottom - viewport.clientHeight);
      }
      setScrollTop(viewport.scrollTop);
    }
  };

  const openEntryContextMenu = (target: EventTarget, anchor: ContextMenuAnchor, selectFirst: boolean) => {
    if (!(target instanceof Element)) return false;
    const element = target.closest<HTMLElement>("[data-explorer-context-row-index]");
    if (!element || !viewportRef.current?.contains(element)) return false;
    const row = rows[Number(element.dataset.explorerContextRowIndex)];
    if (!row || row.kind !== "entry") return false;
    const focused = document.activeElement;
    showContextMenu({
      anchor, selectFirst,
      label: t("contextMenu.explorerAria", { name: row.entry.name }),
      returnFocusTo: () => focused?.isConnected ? focused : viewportRef.current?.querySelector('[tabindex="0"]'),
      entries: explorerEntryContextMenuEntries({
        entry: row.entry, rootDisplayPath, unavailable: stale || rootRemoving, queryBusy,
        expanded: expandedPaths.has(row.disclosureKey), onActivate,
        onToggle: () => onToggleDirectory(row.entry, row.disclosureKey),
        onRefresh: () => { void onLoadEntries(rootId, row.entry.entryId); },
        copyText: copyTextToClipboard, t,
      }),
    });
    return true;
  };

  const handleTreeKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (isContextMenuKey(event) && event.target instanceof Element
      && openEntryContextMenu(event.target, elementContextMenuAnchor(event.target), true)) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    if (activeIndex < 0) return;
    // A page is whatever the reader can currently see. Anything fixed would be
    // wrong for a tree that is docked at wildly different heights.
    const rowsPerPage = Math.max(
      1,
      Math.floor(viewportHeight / EXPLORER_ENTRY_ROW_HEIGHT) - 1,
    );
    let requestedIndex: number | null = null;
    let direction: -1 | 1 = 1;
    if (event.key === "ArrowDown") requestedIndex = activeIndex + 1;
    else if (event.key === "ArrowUp") {
      requestedIndex = activeIndex - 1;
      direction = -1;
    } else if (event.key === "PageDown") requestedIndex = activeIndex + rowsPerPage;
    else if (event.key === "PageUp") {
      requestedIndex = activeIndex - rowsPerPage;
      direction = -1;
    } else if (event.key === "Home") requestedIndex = 0;
    else if (event.key === "End") {
      requestedIndex = rows.length - 1;
      direction = -1;
    } else if (event.key === "ArrowRight") {
      const activeRow = rows[activeIndex];
      if (activeRow.kind !== "entry" || activeRow.entry.structuralKind !== "directory") return;
      event.preventDefault();
      if (!expandedPaths.has(activeRow.disclosureKey)) {
        onToggleDirectory(activeRow.entry, activeRow.disclosureKey);
      } else moveFocus(activeIndex + 1, 1);
      return;
    } else if (event.key === "ArrowLeft") {
      const activeRow = rows[activeIndex];
      event.preventDefault();
      if (
        activeRow.kind === "entry"
        && activeRow.entry.structuralKind === "directory"
        && expandedPaths.has(activeRow.disclosureKey)
      ) {
        onToggleDirectory(activeRow.entry, activeRow.disclosureKey);
        return;
      }
      // A Load more or error row belongs to the directory it reports on, so
      // ArrowLeft leaves it the same way it leaves any other child row.
      const parentIndex = findParentExplorerRow(rows, activeIndex, activeRow.depth);
      if (parentIndex >= 0) moveFocus(parentIndex, -1);
      return;
    }
    if (requestedIndex === null) return;
    event.preventDefault();
    moveFocus(requestedIndex, direction);
  };

  return (
    <div
      className="workspace-explorer-tree"
      ref={viewportRef}
      role="tree"
      aria-label={t("explorer.treeLabel")}
      onKeyDown={handleTreeKeyDown}
      onContextMenu={(event) => {
        if (!openEntryContextMenu(event.target, pointerContextMenuAnchor(event), false)) return;
        event.preventDefault();
        event.stopPropagation();
      }}
      onFocus={() => { focusWithinRef.current = true; }}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) {
          focusWithinRef.current = false;
        }
      }}
      onScroll={(event) => {
        // A hidden Dock frame reports no layout and resets its own scroll. Its
        // clamp must not be mistaken for the reader scrolling to the top.
        if (event.currentTarget.clientHeight === 0) return;
        setScrollTop(event.currentTarget.scrollTop);
      }}
    >
      <div
        className="workspace-explorer-tree__spacer"
        role="presentation"
        style={{
          height: geometry.totalHeight,
          width: contentWidth > 0 ? `max(100%, ${contentWidth}px)` : "100%",
        }}
      >
        {visibleIndexes.map((index) => {
          const row = rows[index];
          const positionedStyle = {
            height: row.height,
            transform: `translateY(${geometry.offsets[index]}px)`,
            ...explorerDepthStyle(row.depth),
          } satisfies CSSProperties;
          if (row.kind !== "entry") {
            return (
              <ExplorerVirtualStateRow
                key={row.key}
                row={row}
                rootId={rootId}
                active={activeRowKey === row.key}
                rowIndex={index}
                style={positionedStyle}
                onFocus={() => setActiveRowKey(row.key)}
                onLoadEntries={onLoadEntries}
              />
            );
          }

          const { entry } = row;
          const expanded = expandedPaths.has(row.disclosureKey);
          if (entry.structuralKind === "directory") {
            return (
              <div
                className="workspace-explorer-tree__row"
                key={row.key}
                data-explorer-context-row-index={index}
                role="treeitem"
                aria-level={row.depth + 1}
                aria-posinset={row.posInSet}
                aria-setsize={row.setSize}
                aria-expanded={expanded}
                style={positionedStyle}
              >
                <button
                  type="button"
                  className="workspace-explorer-entry is-directory"
                  aria-expanded={expanded}
                  aria-disabled={stale || undefined}
                  title={entry.relativeDisplayPath}
                  data-explorer-row-index={index}
                  tabIndex={activeRowKey === row.key ? 0 : -1}
                  onFocus={() => setActiveRowKey(row.key)}
                  onClick={() => {
                    if (stale) return;
                    onToggleDirectory(entry, row.disclosureKey);
                  }}
                >
                  <ExplorerIcon name={expanded ? "chevronDown" : "chevronRight"} />
                  <ExplorerIcon name="folder" />
                  <span
                    className="workspace-explorer-entry__name"
                    data-explorer-row-extent=""
                  >{entry.name}</span>
                  <EntryRecognitionStatus entry={entry} />
                </button>
              </div>
            );
          }

          return (
            <ExplorerFileEntry
              key={row.key}
              rootId={rootId}
              entry={entry}
              rootRemoving={rootRemoving}
              stale={stale}
              style={positionedStyle}
              isOpen={openSourcePaths.has(entryFullPath(rootDisplayPath, entry))}
              isActive={activeSourcePath === entryFullPath(rootDisplayPath, entry)}
              onActivate={onActivate}
              onEntryDragStart={onEntryDragStart}
              onEntryDragEnd={onEntryDragEnd}
              rowIndex={index}
              depth={row.depth}
              posInSet={row.posInSet}
              setSize={row.setSize}
              tabIndex={activeRowKey === row.key ? 0 : -1}
              onFocus={() => setActiveRowKey(row.key)}
            />
          );
        })}
      </div>
    </div>
  );
}

function flattenExplorerRows({
  entries,
  rootCollection,
  expandedPaths,
  depth,
}: {
  entries: WorkspaceEntryBinding[];
  rootCollection: ExplorerCollection;
  expandedPaths: ReadonlySet<string>;
  depth: number;
}): { rows: FlatExplorerRow[]; pendingDisclosures: string[] } {
  const rows: FlatExplorerRow[] = [];
  const pendingDisclosures: string[] = [];

  const appendEntries = (
    items: WorkspaceEntryBinding[],
    itemDepth: number,
    parentKey: string,
  ) => {
    items.forEach((entry, position) => {
      const disclosureKey = explorerDisclosureKey(parentKey, entry);
      rows.push({
        kind: "entry",
        key: explorerEntryRowKey(disclosureKey),
        entry,
        disclosureKey,
        depth: itemDepth,
        height: EXPLORER_ENTRY_ROW_HEIGHT,
        posInSet: position + 1,
        setSize: items.length,
      });
      if (
        entry.structuralKind !== "directory"
        || !expandedPaths.has(disclosureKey)
        || !entry.children
      ) return;
      if (entry.children.status === "idle") {
        pendingDisclosures.push(entry.entryId);
        return;
      }
      appendEntries(entry.children.items, itemDepth + 1, disclosureKey);
      appendCollection(entry.children, itemDepth + 1, disclosureKey, entry.entryId);
    });
  };

  const appendCollection = (
    collection: ExplorerCollection,
    itemDepth: number,
    collectionKey: string,
    parentEntryId?: string,
  ) => {
    // A listing that still has its previous entries is being re-read, not read
    // for the first time. It keeps them on screen and reports the work beside
    // them, so a refresh never blanks the tree a reader is using.
    const busy = collection.status === "loading";
    if (busy && collection.items.length === 0) {
      rows.push({
        kind: "loading",
        key: `collection:${collectionKey}:loading`,
        depth: itemDepth,
        height: EXPLORER_STATE_ROW_HEIGHT,
        parentEntryId,
      });
    } else if (busy && !collection.nextCursor) {
      rows.push({
        kind: "refreshing",
        key: `collection:${collectionKey}:refreshing`,
        depth: itemDepth,
        height: EXPLORER_STATE_ROW_HEIGHT,
        parentEntryId,
      });
    } else if (collection.status === "error") {
      // The failed page is the one to retry, so the cursor travels with the
      // error. Offering a separate Load more beside it would only invite the
      // reader to choose between two names for the same request.
      rows.push({
        kind: "error",
        key: `collection:${collectionKey}:error`,
        depth: itemDepth,
        height: EXPLORER_ERROR_ROW_HEIGHT,
        parentEntryId,
        error: collection.error,
        cursor: collection.nextCursor,
        loaded: collection.items.length,
      });
    } else if (collection.status === "loaded" && collection.items.length === 0) {
      rows.push({
        kind: "empty",
        key: `collection:${collectionKey}:empty`,
        depth: itemDepth,
        height: EXPLORER_STATE_ROW_HEIGHT,
        parentEntryId,
      });
    }
    if (collection.nextCursor && collection.status !== "error") {
      // The row survives its own request so the reader's focus survives with
      // it; it reports the work instead of being replaced by a loading row.
      rows.push({
        kind: "loadMore",
        key: `collection:${collectionKey}:loadMore`,
        depth: itemDepth,
        height: EXPLORER_STATE_ROW_HEIGHT,
        parentEntryId,
        cursor: collection.nextCursor,
        busy,
        loaded: collection.items.length,
      });
    }
    if (collection.truncated) {
      rows.push({
        kind: "truncated",
        key: `collection:${collectionKey}:truncated`,
        depth: itemDepth,
        height: EXPLORER_STATE_ROW_HEIGHT,
        parentEntryId,
        loaded: collection.items.length,
      });
    }
  };

  appendEntries(entries, depth, "");
  appendCollection(rootCollection, depth, "");
  return { rows, pendingDisclosures };
}

function explorerRowGeometry(rows: FlatExplorerRow[]) {
  const offsets: number[] = [];
  let totalHeight = 0;
  for (const row of rows) {
    offsets.push(totalHeight);
    totalHeight += row.height;
  }
  return { offsets, totalHeight };
}

function lowerBoundExplorerOffset(offsets: number[], target: number) {
  let low = 0;
  let high = offsets.length;
  while (low < high) {
    const middle = Math.floor((low + high) / 2);
    if (offsets[middle] < target) low = middle + 1;
    else high = middle;
  }
  return Math.max(0, low - 1);
}

/**
 * Every row a reader can act on or needs to be told about. The cap warning
 * carries no control but reports a real limit on what the tree is showing, so
 * arrow keys must be able to reach it.
 */
function isFocusableExplorerRow(row: FlatExplorerRow) {
  return row.kind === "entry"
    || row.kind === "loadMore"
    || row.kind === "error"
    || row.kind === "truncated";
}

/**
 * The width the widest rendered row needs, measured rather than estimated: a
 * Range over a label reports the text's own laid-out width even while an
 * ellipsis hides the end of it, which no per-character guess can do across
 * scripts and fonts. It has to be the text's width and not the element's — a
 * label that stretches to fill its row would otherwise report the width this
 * measurement just gave the row, and grow without bound.
 * Only rendered rows can be measured, so the reachable width grows as a reader
 * scrolls — the same bargain every virtualized tree makes.
 */
function useMeasuredExplorerContentWidth(
  viewportRef: RefObject<HTMLDivElement | null>,
  rootId: string,
  renderedIndexes: number[],
  rows: FlatExplorerRow[],
  viewportHeight: number,
) {
  const widestRef = useRef(0);
  const measuredRootRef = useRef(rootId);
  const [contentWidth, setContentWidth] = useState(0);

  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport) return;
    // Another Root's names say nothing about this one's, so its reachable
    // width starts over rather than inheriting a stale maximum.
    const rootChanged = measuredRootRef.current !== rootId;
    measuredRootRef.current = rootId;
    const contentLeft = viewport.getBoundingClientRect().left - viewport.scrollLeft;
    const range = document.createRange();
    let widest = rootChanged ? 0 : widestRef.current;
    for (const label of viewport.querySelectorAll<HTMLElement>(
      "[data-explorer-row-extent]",
    )) {
      range.selectNodeContents(label);
      const right = range.getBoundingClientRect().right;
      if (right === 0) continue;
      const extent = Math.ceil(
        right - contentLeft + EXPLORER_ROW_TRAILING_RESERVE_PX,
      );
      if (extent > widest) widest = extent;
    }
    if (!rootChanged && widest === widestRef.current) return;
    widestRef.current = widest;
    setContentWidth(widest);
    // A hidden Dock frame reports no geometry at all, so what it measured
    // there is nothing. Regaining layout is what makes the rows measurable.
  }, [renderedIndexes, rootId, rows, viewportHeight, viewportRef]);

  return contentWidth;
}

function findFocusableExplorerRow(
  rows: FlatExplorerRow[],
  requestedIndex: number,
  direction: -1 | 1,
): number {
  for (
    let index = Math.max(0, Math.min(rows.length - 1, requestedIndex));
    index >= 0 && index < rows.length;
    index += direction
  ) {
    if (isFocusableExplorerRow(rows[index])) return index;
  }
  return -1;
}

function findParentExplorerRow(rows: FlatExplorerRow[], index: number, depth: number) {
  for (let candidate = index - 1; candidate >= 0; candidate -= 1) {
    const row = rows[candidate];
    if (row.kind === "entry" && row.depth < depth) return candidate;
  }
  return -1;
}

function ExplorerVirtualStateRow({
  row,
  rootId,
  active,
  rowIndex,
  style,
  onFocus,
  onLoadEntries,
}: {
  row: Exclude<FlatExplorerRow, { kind: "entry" }>;
  rootId: string;
  active: boolean;
  rowIndex: number;
  style: CSSProperties;
  onFocus(): void;
  onLoadEntries(rootId: string, parentEntryId?: string, cursor?: string): Promise<void>;
}) {
  const { t } = useI18n();
  const common = {
    className: "workspace-explorer-tree__row workspace-explorer-tree__state-row",
    role: "treeitem",
    "aria-level": row.depth + 1,
    style,
  } as const;
  if (row.kind === "loading" || row.kind === "refreshing") {
    return (
      <div {...common} aria-disabled="true">
        <p className="workspace-explorer__state" role="status">
          {t(row.kind === "loading" ? "explorer.loading" : "explorer.refreshing")}
        </p>
      </div>
    );
  }
  if (row.kind === "empty") {
    return (
      <div {...common} aria-disabled="true">
        <p className="workspace-explorer__state">{t("explorer.noEntries")}</p>
      </div>
    );
  }
  if (row.kind === "truncated") {
    return (
      <div {...common}>
        <p
          className="workspace-explorer__state is-warning"
          role="note"
          data-explorer-row-index={rowIndex}
          tabIndex={active ? 0 : -1}
          onFocus={onFocus}
        >
          <span data-explorer-row-extent="">
            {t("explorer.listingCapped", { count: row.loaded ?? 0 })}
          </span>
        </p>
      </div>
    );
  }
  if (row.kind === "loadMore") {
    return (
      <div {...common}>
        {/* Busy, not disabled: disabling the control a reader is standing on
            hands their focus to the document and loses their place. */}
        <button
          type="button"
          className="workspace-explorer__load-more"
          data-explorer-row-index={rowIndex}
          tabIndex={active ? 0 : -1}
          aria-disabled={row.busy || undefined}
          aria-busy={row.busy || undefined}
          onFocus={onFocus}
          onClick={() => {
            if (row.busy) return;
            void onLoadEntries(rootId, row.parentEntryId, row.cursor);
          }}
        >
          <span data-explorer-row-extent="">
            {row.busy
              ? t("explorer.loadingMore")
              : t("explorer.loadMore", { count: row.loaded ?? 0 })}
          </span>
        </button>
      </div>
    );
  }
  return (
    <div {...common}>
      <div className="workspace-explorer__state is-error" role="alert">
        <span title={row.error ?? undefined} data-explorer-row-extent="">
          {row.error ?? t("explorer.loadFailed")}
        </span>
        {/* Retrying the failed page keeps everything already listed, and a
            transient remote failure leaves its Cursor usable. A Cursor dropped
            by the failure does not, so the restart has to stay on offer. */}
        <div className="workspace-explorer__state-actions">
          {row.cursor && (
            <button
              type="button"
              data-explorer-row-index={rowIndex}
              tabIndex={active ? 0 : -1}
              title={t("explorer.retryHelp")}
              onFocus={onFocus}
              onClick={() => void onLoadEntries(rootId, row.parentEntryId, row.cursor)}
            >
              {t("explorer.retry")}
            </button>
          )}
          <button
            type="button"
            data-explorer-row-index={row.cursor ? undefined : rowIndex}
            tabIndex={row.cursor ? -1 : (active ? 0 : -1)}
            title={t("explorer.retryFromStartHelp")}
            onFocus={onFocus}
            onClick={() => void onLoadEntries(rootId, row.parentEntryId)}
          >
            {t("explorer.retryFromStart")}
          </button>
        </div>
      </div>
    </div>
  );
}

function ExplorerFileEntry({
  rootId,
  entry,
  rootRemoving,
  stale,
  style,
  isOpen,
  isActive,
  onActivate,
  onEntryDragStart,
  onEntryDragEnd,
  rowIndex,
  depth,
  posInSet,
  setSize,
  tabIndex,
  onFocus,
}: {
  rootId: string;
  entry: WorkspaceEntryBinding;
  rootRemoving: boolean;
  /** Its Entry reference belongs to a generation a refresh is replacing. */
  stale: boolean;
  style: CSSProperties;
  /** This file is the source of some open Tab, focused or not. */
  isOpen: boolean;
  /** This file is the source of the active Pane's active Tab: the tree's selection. */
  isActive: boolean;
  onActivate(entryId: string, mode: EntryOpenMode, openToSide?: boolean): void;
  onEntryDragStart(payload: WorkspaceEntryDragPayload): void;
  onEntryDragEnd(): void;
  rowIndex?: number;
  depth?: number;
  posInSet?: number;
  setSize?: number;
  tabIndex?: number;
  onFocus?(): void;
}) {
  const { t } = useI18n();
  const openable = explorerEntryIsTarget(entry) && !stale;
  const shortcutHelpId = useId();
  const entryIcon = entry.recognition.status === "candidate"
    ? formatIcon(entry.recognition.targetKind)
    : "dataFile";
  const handleShortcut = (event: ReactKeyboardEvent<HTMLButtonElement>) => {
    if (event.key !== "Enter") return;
    if (event.shiftKey) {
      event.preventDefault();
      onActivate(entry.entryId, "fresh", true);
    } else if (event.altKey) {
      event.preventDefault();
      onActivate(entry.entryId, "fresh");
    }
  };

  return (
    <div
      className="workspace-explorer-file workspace-explorer-tree__row"
      data-explorer-context-row-index={rowIndex}
      role="treeitem"
      aria-level={depth === undefined ? undefined : depth + 1}
      aria-posinset={posInSet}
      aria-setsize={setSize}
      style={style}
    >
      <button
        type="button"
        className={cx("workspace-explorer-entry", "is-file", isActive && "is-active-source")}
        draggable={!rootRemoving && openable}
        disabled={rootRemoving}
        aria-disabled={!openable || undefined}
        aria-keyshortcuts="Alt+Enter Shift+Enter"
        aria-describedby={shortcutHelpId}
        aria-current={isActive ? "true" : undefined}
        title={`${entry.relativeDisplayPath}\n${t("explorer.openOrFocusHelp")}`}
        onClick={(event) => { if (openable) measureUiAction("open",event.nativeEvent,() => onActivate(entry.entryId, "focusOrOpen")); }}
        onKeyDown={openable ? handleShortcut : undefined}
        onDragStart={(event) => {
          const payload = { rootId, entryId: entry.entryId };
          beginWorkspaceEntryDrag(event, payload);
          onEntryDragStart(payload);
        }}
        onDragEnd={onEntryDragEnd}
        data-explorer-row-index={rowIndex}
        tabIndex={tabIndex}
        onFocus={onFocus}
      >
        <span className="workspace-explorer-entry__spacer" aria-hidden="true" />
        <WorkbenchIcon name={entryIcon} />
        <span className="workspace-explorer-entry__label">
          <span className="workspace-explorer-entry__name" data-explorer-row-extent="">{entry.name}</span>
          {isOpen && !isActive && (
            <i
              className="workspace-explorer-entry__open-dot"
              aria-hidden="true"
              title={t("explorer.openElsewhere")}
            />
          )}
        </span>
        <EntryRecognitionStatus entry={entry} />
      </button>
      <span className="visually-hidden" id={shortcutHelpId}>
        {t("explorer.keyboardHelp")}
      </span>
    </div>
  );
}

function EntryRecognitionStatus({ entry }: { entry: WorkspaceEntryBinding }) {
  const { t } = useI18n();
  if (entry.recognition.status === "checking") {
    return (
      <span
        className="workspace-explorer-entry__recognition is-checking"
        title={t("explorer.recognitionChecking")}
        aria-label={t("explorer.recognitionChecking")}
      >
        <span className="spinner" aria-hidden="true" />
      </span>
    );
  }
  if (entry.recognition.status === "unavailable") {
    return (
      <span
        className="workspace-explorer-entry__recognition is-unavailable"
        title={`${t("explorer.recognitionUnavailable")} (${entry.recognition.code})`}
        aria-label={t("explorer.recognitionUnavailable")}
      >!</span>
    );
  }
  return null;
}

type ExplorerIconName =
  | "chevronDown"
  | "chevronRight"
  | "close"
  | "folder"
  | "folderOpen"
  | "refresh";

function ExplorerIcon({ name }: { name: ExplorerIconName }) {
  const workbenchName: Record<ExplorerIconName, Parameters<typeof WorkbenchIcon>[0]["name"]> = {
    chevronDown: "chevronDown",
    chevronRight: "chevron",
    close: "close",
    folder: "folder",
    folderOpen: "folderOpen",
    refresh: "refresh",
  };
  return <WorkbenchIcon name={workbenchName[name]} />;
}

function toggleSetMember(current: ReadonlySet<string>, value: string) {
  const next = new Set(current);
  if (next.has(value)) next.delete(value);
  else next.add(value);
  return next;
}

function withSetMembers(current: ReadonlySet<string>, values: readonly string[]) {
  if (values.every((value) => current.has(value))) return current;
  return new Set([...current, ...values]);
}

function explorerDepthStyle(depth: number) {
  return {
    "--explorer-indent": `${Math.min(5, Math.max(0, depth)) * 8}px`,
  } as CSSProperties;
}
