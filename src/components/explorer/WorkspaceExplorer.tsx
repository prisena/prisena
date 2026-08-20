import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { useI18n } from "../../i18n";
import { useObservedSize } from "../../shared/useObservedSize";
import type {
  PaneId,
  WorkspaceEntryBinding,
  WorkspaceRootBinding,
} from "../../types";
import {
  beginWorkspaceEntryDrag,
  type WorkspaceEntryDragPayload,
} from "../workbench/DocumentTabSplitDrag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { cx } from "../../shared/classNames";

type EntryOpenMode = "focusOrOpen" | "fresh";

interface WorkspaceExplorerProps {
  /** A Dock View frame can own the title and actions while this component
   * retains only the discovery tree and its local disclosure state. */
  contentOnly?: boolean;
  presentation: WorkspaceExplorerPresentation;
  /** One Root at a time; opening a folder replaces whichever one is open. */
  root: WorkspaceRootBinding | null;
  activePaneId: PaneId;
  opening: boolean;
  /** The source path of every open Tab, across every Pane. */
  openSourcePaths: ReadonlySet<string>;
  /** The source path of the Tab that is active in each Pane. */
  activeSourcePaths: ReadonlySet<string>;
  onAddRoot(): Promise<void>;
  onLoadEntries(
    rootId: string,
    parentEntryId?: string,
    cursor?: string,
  ): Promise<void>;
  onActivateEntry(
    rootId: string,
    entryId: string,
    options: {
      mode: EntryOpenMode;
      targetPaneId: PaneId;
      openToSide?: boolean;
    },
  ): Promise<void>;
  onRemoveRoot(rootId: string): Promise<boolean>;
  onEntryDragStart(payload: WorkspaceEntryDragPayload): void;
  onEntryDragEnd(): void;
}

export interface WorkspaceExplorerPresentation {
  readonly rootExpanded: boolean;
  readonly expandedDirectories: ReadonlySet<string>;
  readonly announcement: string;
  readonly setRootExpanded: Dispatch<SetStateAction<boolean>>;
  readonly setExpandedDirectories: Dispatch<SetStateAction<ReadonlySet<string>>>;
  readonly setAnnouncement: Dispatch<SetStateAction<string>>;
}

/**
 * Keeps the discovery tree's ephemeral disclosure state above the Dock host,
 * so moving or responsively suppressing its View does not reset the tree.
 */
export function useWorkspaceExplorerPresentation(
  rootId: string | null,
): WorkspaceExplorerPresentation {
  const [rootExpanded, setRootExpanded] = useState(true);
  const [expandedDirectories, setExpandedDirectories] = useState<
    ReadonlySet<string>
  >(() => new Set());
  const [announcement, setAnnouncement] = useState("");

  useEffect(() => {
    setRootExpanded(true);
    setExpandedDirectories((current) => (current.size === 0 ? current : new Set()));
  }, [rootId]);

  return {
    rootExpanded,
    expandedDirectories,
    announcement,
    setRootExpanded,
    setExpandedDirectories,
    setAnnouncement,
  };
}

export function WorkspaceExplorer({
  contentOnly = false,
  presentation,
  root,
  activePaneId,
  opening,
  openSourcePaths,
  activeSourcePaths,
  onAddRoot,
  onLoadEntries,
  onActivateEntry,
  onRemoveRoot,
  onEntryDragStart,
  onEntryDragEnd,
}: WorkspaceExplorerProps) {
  const { t } = useI18n();
  const {
    rootExpanded,
    expandedDirectories,
    announcement,
    setRootExpanded,
    setExpandedDirectories,
    setAnnouncement,
  } = presentation;

  const toggleDirectory = (rootId: string, entry: WorkspaceEntryBinding) => {
    const key = directoryKey(rootId, entry.entryId);
    const willOpen = !expandedDirectories.has(key);
    setExpandedDirectories((current) => toggleSetMember(current, key));
    if (willOpen && entry.children?.status === "idle") {
      void onLoadEntries(rootId, entry.entryId);
    }
  };

  const activate = (
    rootId: string,
    entryId: string,
    mode: EntryOpenMode,
    openToSide = false,
  ) => {
    void onActivateEntry(rootId, entryId, {
      mode,
      targetPaneId: activePaneId,
      openToSide,
    });
  };

  const refreshRoot = (rootId: string) => {
    setExpandedDirectories((current) => new Set(
      [...current].filter((key) => rootIdFromDirectoryKey(key) !== rootId),
    ));
    void onLoadEntries(rootId);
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

  return (
    <aside
      className={cx("workspace-explorer", contentOnly && "is-content-only")}
      aria-label={t("explorer.ariaLabel")}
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
            disabled={opening}
            onClick={() => void onAddRoot()}
          >
            <ExplorerIcon name="folderOpen" />
          </button>
        </header>
      )}
      <div className="workspace-explorer__roots">
        {root ? (
          <WorkspaceRootSection
            root={root}
            expanded={rootExpanded}
            expandedDirectories={expandedDirectories}
            opening={opening}
            openSourcePaths={openSourcePaths}
            activeSourcePaths={activeSourcePaths}
            onToggle={() => setRootExpanded((current) => !current)}
            onToggleDirectory={(entry) => toggleDirectory(root.rootId, entry)}
            onLoadEntries={onLoadEntries}
            onActivate={(entryId, mode, openToSide) => (
              activate(root.rootId, entryId, mode, openToSide)
            )}
            onRefresh={() => refreshRoot(root.rootId)}
            onRemove={() => void removeRoot(root)}
            onEntryDragStart={onEntryDragStart}
            onEntryDragEnd={onEntryDragEnd}
          />
        ) : (
          <div className="workspace-explorer__empty">
            <ExplorerIcon name="folder" />
            <strong>{t("explorer.emptyTitle")}</strong>
            <p>{t("explorer.emptyMessage")}</p>
            <button
              type="button"
              disabled={opening}
              onClick={() => void onAddRoot()}
            >
              <ExplorerIcon name="folderOpen" />
              {t("explorer.openFolder")}
            </button>
          </div>
        )}
      </div>
      <footer className="workspace-explorer__footer">
        <span>{t("explorer.discoveryOnly")}</span>
        <small>{t("explorer.revisionHelp")}</small>
      </footer>
      <span className="visually-hidden" aria-live="polite">{announcement}</span>
    </aside>
  );
}

function WorkspaceRootSection({
  root,
  expanded,
  expandedDirectories,
  opening,
  openSourcePaths,
  activeSourcePaths,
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
  expanded: boolean;
  expandedDirectories: ReadonlySet<string>;
  opening: boolean;
  openSourcePaths: ReadonlySet<string>;
  activeSourcePaths: ReadonlySet<string>;
  onToggle(): void;
  onToggleDirectory(entry: WorkspaceEntryBinding): void;
  onLoadEntries(rootId: string, parentEntryId?: string, cursor?: string): Promise<void>;
  onActivate(entryId: string, mode: EntryOpenMode, openToSide?: boolean): void;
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
          <span>
            <strong>{root.displayName}</strong>
            <small>{root.displayPath}</small>
          </span>
        </button>
        <span className="workspace-explorer-root__kind">
          {t(root.kind === "objectStore" ? "explorer.remote" : "explorer.local")}
        </span>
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
            expandedDirectories={expandedDirectories}
            opening={opening || root.removing}
            openSourcePaths={openSourcePaths}
            activeSourcePaths={activeSourcePaths}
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

const EXPLORER_ENTRY_ROW_HEIGHT = 28;
const EXPLORER_STATE_ROW_HEIGHT = 34;
const EXPLORER_ERROR_ROW_HEIGHT = 52;
const EXPLORER_OVERSCAN_PX = 224;

type ExplorerCollection = WorkspaceRootBinding["entries"];

type FlatExplorerRow =
  | {
      kind: "entry";
      key: string;
      entry: WorkspaceEntryBinding;
      depth: number;
      height: number;
    }
  | {
      kind: "loading" | "empty" | "loadMore" | "truncated" | "error";
      key: string;
      depth: number;
      height: number;
      parentEntryId?: string;
      cursor?: string;
      error?: string | null;
    };

function VirtualizedExplorerTree({
  rootId,
  rootDisplayPath,
  entries,
  rootCollection,
  expandedDirectories,
  opening,
  openSourcePaths,
  activeSourcePaths,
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
  expandedDirectories: ReadonlySet<string>;
  opening: boolean;
  openSourcePaths: ReadonlySet<string>;
  activeSourcePaths: ReadonlySet<string>;
  depth?: number;
  onToggleDirectory(entry: WorkspaceEntryBinding): void;
  onLoadEntries(rootId: string, parentEntryId?: string, cursor?: string): Promise<void>;
  onActivate(entryId: string, mode: EntryOpenMode, openToSide?: boolean): void;
  onEntryDragStart(payload: WorkspaceEntryDragPayload): void;
  onEntryDragEnd(): void;
}) {
  const viewportRef = useRef<HTMLDivElement>(null);
  const { height: viewportHeight } = useObservedSize(viewportRef);
  const [scrollTop, setScrollTop] = useState(0);
  const [activeRowKey, setActiveRowKey] = useState<string | null>(null);
  const rows = useMemo(
    () => flattenExplorerRows({
      rootId,
      entries,
      rootCollection,
      expandedDirectories,
      depth,
    }),
    [depth, entries, expandedDirectories, rootCollection, rootId],
  );
  const geometry = useMemo(() => explorerRowGeometry(rows), [rows]);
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

  useEffect(() => {
    if (rows.length === 0) {
      setActiveRowKey(null);
      return;
    }
    if (activeIndex >= 0 && isFocusableExplorerRow(rows[activeIndex])) return;
    setActiveRowKey(rows.find(isFocusableExplorerRow)?.key ?? null);
  }, [activeIndex, rows]);

  const moveFocus = (requestedIndex: number, direction: -1 | 1) => {
    const nextIndex = findFocusableExplorerRow(rows, requestedIndex, direction);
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
    }
    window.requestAnimationFrame(() => {
      viewportRef.current
        ?.querySelector<HTMLElement>(`[data-explorer-row-index="${nextIndex}"]`)
        ?.focus({ preventScroll: true });
    });
  };

  const handleTreeKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (activeIndex < 0) return;
    let requestedIndex: number | null = null;
    let direction: -1 | 1 = 1;
    if (event.key === "ArrowDown") requestedIndex = activeIndex + 1;
    else if (event.key === "ArrowUp") {
      requestedIndex = activeIndex - 1;
      direction = -1;
    } else if (event.key === "Home") requestedIndex = 0;
    else if (event.key === "End") {
      requestedIndex = rows.length - 1;
      direction = -1;
    } else if (event.key === "ArrowRight") {
      const activeRow = rows[activeIndex];
      if (activeRow.kind !== "entry" || activeRow.entry.structuralKind !== "directory") return;
      const expanded = expandedDirectories.has(directoryKey(rootId, activeRow.entry.entryId));
      event.preventDefault();
      if (!expanded) onToggleDirectory(activeRow.entry);
      else moveFocus(activeIndex + 1, 1);
      return;
    } else if (event.key === "ArrowLeft") {
      const activeRow = rows[activeIndex];
      if (activeRow.kind !== "entry") return;
      const expanded = activeRow.entry.structuralKind === "directory"
        && expandedDirectories.has(directoryKey(rootId, activeRow.entry.entryId));
      event.preventDefault();
      if (expanded) {
        onToggleDirectory(activeRow.entry);
        return;
      }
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
      aria-label="Workspace entries"
      onKeyDown={handleTreeKeyDown}
      onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)}
    >
      <div
        className="workspace-explorer-tree__spacer"
        style={{
          height: geometry.totalHeight,
          width: `max(100%, ${geometry.contentWidth}px)`,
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
          const expanded = expandedDirectories.has(directoryKey(rootId, entry.entryId));
          if (entry.structuralKind === "directory") {
            const table = entry.recognition.status === "candidate"
              && entry.recognition.targetKind === "paimon";
            return (
              <div
                className="workspace-explorer-tree__row"
                key={row.key}
                role="treeitem"
                aria-level={row.depth + 1}
                aria-expanded={expanded}
                style={positionedStyle}
              >
                {table ? (
                  <ExplorerTableEntry
                    rootId={rootId}
                    entry={entry}
                    expanded={expanded}
                    opening={opening}
                    isOpen={openSourcePaths.has(entryFullPath(rootDisplayPath, entry))}
                    isActive={activeSourcePaths.has(entryFullPath(rootDisplayPath, entry))}
                    onToggleDirectory={onToggleDirectory}
                    onActivate={onActivate}
                    onEntryDragStart={onEntryDragStart}
                    onEntryDragEnd={onEntryDragEnd}
                    rowIndex={index}
                    tabIndex={activeRowKey === row.key ? 0 : -1}
                    onFocus={() => setActiveRowKey(row.key)}
                  />
                ) : (
                  <button
                    type="button"
                    className="workspace-explorer-entry is-directory"
                    aria-expanded={expanded}
                    title={entry.relativeDisplayPath}
                    data-explorer-row-index={index}
                    tabIndex={activeRowKey === row.key ? 0 : -1}
                    onFocus={() => setActiveRowKey(row.key)}
                    onClick={() => onToggleDirectory(entry)}
                  >
                    <ExplorerIcon name={expanded ? "chevronDown" : "chevronRight"} />
                    <ExplorerIcon name="folder" />
                    <span>{entry.name}</span>
                    <EntryRecognitionStatus entry={entry} />
                  </button>
                )}
              </div>
            );
          }

          return (
            <ExplorerFileEntry
              key={row.key}
              rootId={rootId}
              entry={entry}
              opening={opening}
              style={positionedStyle}
              isOpen={openSourcePaths.has(entryFullPath(rootDisplayPath, entry))}
              isActive={activeSourcePaths.has(entryFullPath(rootDisplayPath, entry))}
              onActivate={onActivate}
              onEntryDragStart={onEntryDragStart}
              onEntryDragEnd={onEntryDragEnd}
              rowIndex={index}
              depth={row.depth}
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
  rootId,
  entries,
  rootCollection,
  expandedDirectories,
  depth,
}: {
  rootId: string;
  entries: WorkspaceEntryBinding[];
  rootCollection: ExplorerCollection;
  expandedDirectories: ReadonlySet<string>;
  depth: number;
}): FlatExplorerRow[] {
  const rows: FlatExplorerRow[] = [];

  const appendEntries = (items: WorkspaceEntryBinding[], itemDepth: number) => {
    for (const entry of items) {
      rows.push({
        kind: "entry",
        key: `entry:${entry.entryId}`,
        entry,
        depth: itemDepth,
        height: EXPLORER_ENTRY_ROW_HEIGHT,
      });
      if (
        entry.structuralKind === "directory"
        && expandedDirectories.has(directoryKey(rootId, entry.entryId))
        && entry.children
      ) {
        appendEntries(entry.children.items, itemDepth + 1);
        appendCollection(entry.children, itemDepth + 1, entry.entryId);
      }
    }
  };

  const appendCollection = (
    collection: ExplorerCollection,
    itemDepth: number,
    parentEntryId?: string,
  ) => {
    const collectionKey = parentEntryId ?? "root";
    if (collection.status === "loading") {
      rows.push({
        kind: "loading",
        key: `collection:${collectionKey}:loading`,
        depth: itemDepth,
        height: EXPLORER_STATE_ROW_HEIGHT,
        parentEntryId,
      });
    } else if (collection.status === "error") {
      rows.push({
        kind: "error",
        key: `collection:${collectionKey}:error`,
        depth: itemDepth,
        height: EXPLORER_ERROR_ROW_HEIGHT,
        parentEntryId,
        error: collection.error,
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
    if (collection.nextCursor) {
      rows.push({
        kind: "loadMore",
        key: `collection:${collectionKey}:loadMore`,
        depth: itemDepth,
        height: EXPLORER_STATE_ROW_HEIGHT,
        parentEntryId,
        cursor: collection.nextCursor,
      });
    }
    if (collection.truncated) {
      rows.push({
        kind: "truncated",
        key: `collection:${collectionKey}:truncated`,
        depth: itemDepth,
        height: EXPLORER_STATE_ROW_HEIGHT,
        parentEntryId,
      });
    }
  };

  appendEntries(entries, depth);
  appendCollection(rootCollection, depth);
  return rows;
}

function explorerRowGeometry(rows: FlatExplorerRow[]) {
  const offsets: number[] = [];
  let totalHeight = 0;
  let contentWidth = 0;
  for (const row of rows) {
    offsets.push(totalHeight);
    totalHeight += row.height;
    contentWidth = Math.max(contentWidth, estimateExplorerRowWidth(row));
  }
  return { offsets, totalHeight, contentWidth: Math.max(280, contentWidth) };
}

function estimateExplorerRowWidth(row: FlatExplorerRow) {
  const indentation = row.depth * 14;
  if (row.kind !== "entry") {
    const messageLength = row.kind === "error" ? (row.error?.length ?? 32) : 24;
    return indentation + 72 + messageLength * 7;
  }
  const labelWidth = Array.from(row.entry.name).length * 7.5;
  const trailingWidth = row.entry.recognition.status === "candidate"
    && row.entry.recognition.targetKind === "paimon"
    ? 82
    : row.entry.recognition.status === "checking"
        || row.entry.recognition.status === "unavailable"
      ? 24
      : 0;
  return Math.ceil(indentation + 74 + labelWidth + trailingWidth);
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

function isFocusableExplorerRow(row: FlatExplorerRow) {
  return row.kind === "entry" || row.kind === "loadMore" || row.kind === "error";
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
  if (row.kind === "loading") {
    return <div {...common}><p className="workspace-explorer__state" role="status">{t("explorer.loading")}</p></div>;
  }
  if (row.kind === "empty") {
    return <div {...common}><p className="workspace-explorer__state">{t("explorer.noEntries")}</p></div>;
  }
  if (row.kind === "truncated") {
    return <div {...common}><p className="workspace-explorer__state is-warning" role="note">{t("explorer.listingCapped")}</p></div>;
  }
  if (row.kind === "loadMore") {
    return (
      <div {...common}>
        <button
          type="button"
          className="workspace-explorer__load-more"
          data-explorer-row-index={rowIndex}
          tabIndex={active ? 0 : -1}
          onFocus={onFocus}
          onClick={() => void onLoadEntries(rootId, row.parentEntryId, row.cursor)}
        >
          {t("explorer.loadMore")}
        </button>
      </div>
    );
  }
  return (
    <div {...common}>
      <div className="workspace-explorer__state is-error" role="alert">
        <span title={row.error ?? undefined}>{row.error ?? t("explorer.loadFailed")}</span>
        <button
          type="button"
          data-explorer-row-index={rowIndex}
          tabIndex={active ? 0 : -1}
          onFocus={onFocus}
          onClick={() => void onLoadEntries(rootId, row.parentEntryId)}
        >
          {t("explorer.retryFromStart")}
        </button>
      </div>
    </div>
  );
}

/**
 * The absolute path an entry names, reconstructed for local display-side
 * comparison only. This never crosses into a native call — path authorization
 * still runs through the opaque entryId, exactly as ADR-0014 requires.
 */
function entryFullPath(rootDisplayPath: string, entry: WorkspaceEntryBinding): string {
  return entry.relativeDisplayPath
    ? `${rootDisplayPath}/${entry.relativeDisplayPath}`
    : rootDisplayPath;
}

/**
 * A Paimon table directory. Its own row activates the table, and a separate
 * chevron discloses its contents — the two are different intentions, so they
 * are different controls rather than one click that has to guess.
 */
function ExplorerTableEntry({
  rootId,
  entry,
  expanded,
  opening,
  isOpen,
  isActive,
  onToggleDirectory,
  onActivate,
  onEntryDragStart,
  onEntryDragEnd,
  rowIndex,
  tabIndex,
  onFocus,
}: {
  rootId: string;
  entry: WorkspaceEntryBinding;
  expanded: boolean;
  opening: boolean;
  /** This table is the source of some open Tab, focused or not. */
  isOpen: boolean;
  /** This table is the source of the Tab that is active in some Pane. */
  isActive: boolean;
  onToggleDirectory(entry: WorkspaceEntryBinding): void;
  onActivate(entryId: string, mode: EntryOpenMode, openToSide?: boolean): void;
  onEntryDragStart(payload: WorkspaceEntryDragPayload): void;
  onEntryDragEnd(): void;
  rowIndex?: number;
  tabIndex?: number;
  onFocus?(): void;
}) {
  const { t } = useI18n();
  const shortcutHelpId = useId();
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
    <div className="workspace-explorer-table">
      <button
        type="button"
        className="workspace-explorer-table__disclosure"
        aria-expanded={expanded}
        aria-label={t("explorer.discloseTable", { name: entry.name })}
        onClick={() => onToggleDirectory(entry)}
        tabIndex={-1}
      >
        <ExplorerIcon name={expanded ? "chevronDown" : "chevronRight"} />
      </button>
      <button
        type="button"
        className={cx("workspace-explorer-entry", "is-table", isActive && "is-active-source")}
        draggable={!opening}
        disabled={opening}
        aria-keyshortcuts="Alt+Enter Shift+Enter"
        aria-describedby={shortcutHelpId}
        aria-current={isActive ? "true" : undefined}
        title={`${entry.relativeDisplayPath}\n${t("explorer.openTableHelp")}`}
        onClick={() => onActivate(entry.entryId, "focusOrOpen")}
        onKeyDown={handleShortcut}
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
        <WorkbenchIcon name="paimon" />
        <span className="workspace-explorer-entry__label">
          <span className="workspace-explorer-entry__name">{entry.name}</span>
          <span className="workspace-explorer-table__badge">
            {t("explorer.tableBadge")}
          </span>
          {isOpen && !isActive && (
            <i
              className="workspace-explorer-entry__open-dot"
              aria-hidden="true"
              title={t("explorer.openElsewhere")}
            />
          )}
        </span>
      </button>
      <span className="visually-hidden" id={shortcutHelpId}>
        {t("explorer.keyboardHelp")}
      </span>
    </div>
  );
}

function ExplorerFileEntry({
  rootId,
  entry,
  opening,
  style,
  isOpen,
  isActive,
  onActivate,
  onEntryDragStart,
  onEntryDragEnd,
  rowIndex,
  depth,
  tabIndex,
  onFocus,
}: {
  rootId: string;
  entry: WorkspaceEntryBinding;
  opening: boolean;
  style: CSSProperties;
  /** This file is the source of some open Tab, focused or not. */
  isOpen: boolean;
  /** This file is the source of the Tab that is active in some Pane. */
  isActive: boolean;
  onActivate(entryId: string, mode: EntryOpenMode, openToSide?: boolean): void;
  onEntryDragStart(payload: WorkspaceEntryDragPayload): void;
  onEntryDragEnd(): void;
  rowIndex?: number;
  depth?: number;
  tabIndex?: number;
  onFocus?(): void;
}) {
  const { t } = useI18n();
  const openable = entry.recognition.status === "candidate"
    && entry.recognition.targetKind === "parquet";
  const shortcutHelpId = useId();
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
      role="treeitem"
      aria-level={depth === undefined ? undefined : depth + 1}
      style={style}
    >
      <button
        type="button"
        className={cx("workspace-explorer-entry", "is-file", isActive && "is-active-source")}
        draggable={!opening && openable}
        disabled={opening}
        aria-disabled={!openable || undefined}
        aria-keyshortcuts="Alt+Enter Shift+Enter"
        aria-describedby={shortcutHelpId}
        aria-current={isActive ? "true" : undefined}
        title={`${entry.relativeDisplayPath}\n${t("explorer.openOrFocusHelp")}`}
        onClick={() => openable && onActivate(entry.entryId, "focusOrOpen")}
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
        <WorkbenchIcon name="parquet" />
        <span className="workspace-explorer-entry__label">
          <span className="workspace-explorer-entry__name">{entry.name}</span>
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
  | "file"
  | "folder"
  | "folderOpen"
  | "refresh";

function ExplorerIcon({ name }: { name: ExplorerIconName }) {
  const workbenchName: Record<ExplorerIconName, Parameters<typeof WorkbenchIcon>[0]["name"]> = {
    chevronDown: "chevronDown",
    chevronRight: "chevron",
    close: "close",
    file: "parquet",
    folder: "folder",
    folderOpen: "folderOpen",
    refresh: "refresh",
  };
  return <WorkbenchIcon name={workbenchName[name]} />;
}

function directoryKey(rootId: string, entryId: string) {
  return `${rootId}\u0000${entryId}`;
}

function rootIdFromDirectoryKey(key: string) {
  const separator = key.indexOf("\u0000");
  return separator < 0 ? key : key.slice(0, separator);
}

function toggleSetMember(current: ReadonlySet<string>, value: string) {
  const next = new Set(current);
  if (next.has(value)) next.delete(value);
  else next.add(value);
  return next;
}

function explorerDepthStyle(depth: number) {
  return {
    "--explorer-indent": `${Math.min(5, Math.max(0, depth)) * 14}px`,
  } as CSSProperties;
}
