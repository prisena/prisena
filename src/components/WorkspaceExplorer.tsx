import {
  useEffect,
  useId,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { useI18n } from "../i18n";
import type {
  PaneId,
  WorkspaceEntryBinding,
  WorkspaceRootBinding,
} from "../types";
import {
  beginWorkspaceEntryDrag,
  type WorkspaceEntryDragPayload,
} from "./DocumentTabSplitDrag";

type EntryOpenMode = "focusOrOpen" | "fresh";

interface WorkspaceExplorerProps {
  roots: WorkspaceRootBinding[];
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

export function WorkspaceExplorer({
  roots,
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
  const [panelOpen, setPanelOpen] = useState(true);
  const [expandedRoots, setExpandedRoots] = useState<ReadonlySet<string>>(
    () => new Set(roots.map((root) => root.rootId)),
  );
  const [expandedDirectories, setExpandedDirectories] = useState<
    ReadonlySet<string>
  >(() => new Set());
  const knownRootIds = useRef(new Set(roots.map((root) => root.rootId)));
  const [announcement, setAnnouncement] = useState("");

  useEffect(() => {
    const currentRootIds = new Set(roots.map((root) => root.rootId));
    const previousRootIds = knownRootIds.current;
    setExpandedRoots((current) => {
      const next = new Set(
        [...current].filter((rootId) => currentRootIds.has(rootId)),
      );
      for (const rootId of currentRootIds) {
        if (!previousRootIds.has(rootId)) next.add(rootId);
      }
      return sameSet(current, next) ? current : next;
    });
    setExpandedDirectories((current) => {
      const next = new Set(
        [...current].filter((key) => currentRootIds.has(rootIdFromDirectoryKey(key))),
      );
      return sameSet(current, next) ? current : next;
    });
    knownRootIds.current = currentRootIds;
  }, [roots]);

  const toggleRoot = (rootId: string) => {
    setExpandedRoots((current) => toggleSetMember(current, rootId));
  };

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

  const removeRoot = async (root: WorkspaceRootBinding) => {
    const removed = await onRemoveRoot(root.rootId);
    if (!removed) {
      setAnnouncement(t("explorer.rootRemoveFailed", { name: root.displayName }));
      return;
    }
    setAnnouncement(t("explorer.rootRemoved", { name: root.displayName }));
    window.requestAnimationFrame(() => {
      document.getElementById("workspace-add-root-button")?.focus();
    });
  };

  return (
    <aside
      className={`workspace-explorer ${panelOpen ? "is-open" : "is-collapsed"}`}
      aria-label={t("explorer.ariaLabel")}
    >
      <nav className="workspace-activity-rail" aria-label={t("explorer.activitiesAria")}>
        <button
          type="button"
          className="is-active"
          aria-label={panelOpen ? t("explorer.hide") : t("explorer.show")}
          aria-controls="workspace-explorer-panel"
          aria-expanded={panelOpen}
          aria-pressed={panelOpen}
          onClick={() => setPanelOpen((current) => !current)}
        >
          <ExplorerIcon name="files" />
        </button>
      </nav>
      {panelOpen && (
        <div className="workspace-explorer__panel" id="workspace-explorer-panel">
          <header className="workspace-explorer__heading">
            <div>
              <span>{t("explorer.kicker")}</span>
              <strong>{t("explorer.title")}</strong>
            </div>
            <button
              id="workspace-add-root-button"
              type="button"
              aria-label={t("explorer.addRoot")}
              title={t("explorer.addRoot")}
              disabled={opening}
              onClick={() => void onAddRoot()}
            >
              <ExplorerIcon name="plus" />
            </button>
          </header>
          <div className="workspace-explorer__roots">
            {roots.length === 0 ? (
              <div className="workspace-explorer__empty">
                <ExplorerIcon name="folder" />
                <strong>{t("explorer.emptyTitle")}</strong>
                <p>{t("explorer.emptyMessage")}</p>
                <button
                  type="button"
                  disabled={opening}
                  onClick={() => void onAddRoot()}
                >
                  <ExplorerIcon name="plus" />
                  {t("explorer.addRoot")}
                </button>
              </div>
            ) : (
              roots.map((root) => (
                <WorkspaceRootSection
                  key={root.rootId}
                  root={root}
                  expanded={expandedRoots.has(root.rootId)}
                  expandedDirectories={expandedDirectories}
                  opening={opening}
                  openSourcePaths={openSourcePaths}
                  activeSourcePaths={activeSourcePaths}
                  onToggle={() => toggleRoot(root.rootId)}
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
              ))
            )}
            {roots.length > 0 && (
              <button
                type="button"
                className="workspace-explorer__add-root"
                disabled={opening}
                onClick={() => void onAddRoot()}
              >
                <ExplorerIcon name="plus" />
                <span>
                  <strong>{t("explorer.addRoot")}</strong>
                  <small>{t("explorer.addRootHelp")}</small>
                </span>
              </button>
            )}
          </div>
          <footer className="workspace-explorer__footer">
            <span>{t("explorer.discoveryOnly")}</span>
            <small>{t("explorer.revisionHelp")}</small>
          </footer>
          <span className="visually-hidden" aria-live="polite">{announcement}</span>
        </div>
      )}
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
        <span className="workspace-explorer-root__kind">{t("explorer.local")}</span>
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
          <ExplorerEntryList
            rootId={root.rootId}
            rootDisplayPath={root.displayPath}
            entries={root.entries.items}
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
          <ExplorerCollectionState
            state={root.entries.status}
            error={root.entries.error}
            empty={root.entries.items.length === 0}
            truncated={root.entries.truncated}
            nextCursor={root.entries.nextCursor}
            onRetry={() => void onLoadEntries(root.rootId)}
            onLoadMore={(cursor) => void onLoadEntries(root.rootId, undefined, cursor)}
          />
        </div>
      )}
    </section>
  );
}

function ExplorerEntryList({
  rootId,
  rootDisplayPath,
  entries,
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
  return (
    <ul className="workspace-explorer-entries">
      {entries.map((entry) => {
        const expanded = expandedDirectories.has(directoryKey(rootId, entry.entryId));
        const style = explorerDepthStyle(depth);
        if (entry.kind === "directory" || entry.kind === "paimonTableCandidate") {
          const children = entry.children;
          const table = entry.kind === "paimonTableCandidate";
          return (
            <li key={entry.entryId} style={style}>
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
                />
              ) : (
                <button
                  type="button"
                  className="workspace-explorer-entry is-directory"
                  aria-expanded={expanded}
                  title={entry.relativeDisplayPath}
                  onClick={() => onToggleDirectory(entry)}
                >
                  <ExplorerIcon name={expanded ? "chevronDown" : "chevronRight"} />
                  <ExplorerIcon name="folder" />
                  <span>{entry.name}</span>
                </button>
              )}
              {expanded && children && (
                <>
                  <ExplorerEntryList
                    rootId={rootId}
                    rootDisplayPath={rootDisplayPath}
                    entries={children.items}
                    expandedDirectories={expandedDirectories}
                    opening={opening}
                    openSourcePaths={openSourcePaths}
                    activeSourcePaths={activeSourcePaths}
                    depth={depth + 1}
                    onToggleDirectory={onToggleDirectory}
                    onLoadEntries={onLoadEntries}
                    onActivate={onActivate}
                    onEntryDragStart={onEntryDragStart}
                    onEntryDragEnd={onEntryDragEnd}
                  />
                  <ExplorerCollectionState
                    state={children.status}
                    error={children.error}
                    empty={children.items.length === 0}
                    truncated={children.truncated}
                    nextCursor={children.nextCursor}
                    depth={depth + 1}
                    onRetry={() => void onLoadEntries(rootId, entry.entryId)}
                    onLoadMore={(cursor) => (
                      void onLoadEntries(rootId, entry.entryId, cursor)
                    )}
                  />
                </>
              )}
            </li>
          );
        }

        return (
          <ExplorerFileEntry
            key={entry.entryId}
            rootId={rootId}
            entry={entry}
            opening={opening}
            style={style}
            isOpen={openSourcePaths.has(entryFullPath(rootDisplayPath, entry))}
            isActive={activeSourcePaths.has(entryFullPath(rootDisplayPath, entry))}
            onActivate={onActivate}
            onEntryDragStart={onEntryDragStart}
            onEntryDragEnd={onEntryDragEnd}
          />
        );
      })}
    </ul>
  );
}

/**
 * The absolute path an entry names, reconstructed for local display-side
 * comparison only. This never crosses into a native call — path authorization
 * still runs through the opaque entryId, exactly as ADR-0014 requires.
 */
function entryFullPath(rootDisplayPath: string, entry: WorkspaceEntryBinding): string {
  return `${rootDisplayPath}/${entry.relativeDisplayPath}`;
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
      >
        <ExplorerIcon name={expanded ? "chevronDown" : "chevronRight"} />
      </button>
      <button
        type="button"
        className={`workspace-explorer-entry is-table${isActive ? " is-active-source" : ""}`}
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
      >
        <ExplorerIcon name="folder" />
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
        <span className="workspace-explorer-table__badge">
          {t("explorer.tableBadge")}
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
    <li className="workspace-explorer-file" style={style}>
      <button
        type="button"
        className={`workspace-explorer-entry is-file${isActive ? " is-active-source" : ""}`}
        draggable={!opening}
        disabled={opening}
        aria-keyshortcuts="Alt+Enter Shift+Enter"
        aria-describedby={shortcutHelpId}
        aria-current={isActive ? "true" : undefined}
        title={`${entry.relativeDisplayPath}\n${t("explorer.openOrFocusHelp")}`}
        onClick={() => onActivate(entry.entryId, "focusOrOpen")}
        onKeyDown={handleShortcut}
        onDragStart={(event) => {
          const payload = { rootId, entryId: entry.entryId };
          beginWorkspaceEntryDrag(event, payload);
          onEntryDragStart(payload);
        }}
        onDragEnd={onEntryDragEnd}
      >
        <span className="workspace-explorer-entry__spacer" aria-hidden="true" />
        <ExplorerIcon name="file" />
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
      </button>
      <span className="visually-hidden" id={shortcutHelpId}>
        {t("explorer.keyboardHelp")}
      </span>
      <div className="workspace-explorer-file__actions">
        <button
          type="button"
          tabIndex={-1}
          disabled={opening}
          aria-label={t("explorer.openFresh", { name: entry.name })}
          title={t("explorer.openFreshHelp")}
          onClick={() => onActivate(entry.entryId, "fresh")}
        >
          <ExplorerIcon name="duplicate" />
        </button>
        <button
          type="button"
          tabIndex={-1}
          disabled={opening}
          aria-label={t("explorer.openFreshSide", { name: entry.name })}
          title={t("explorer.openFreshSideHelp")}
          onClick={() => onActivate(entry.entryId, "fresh", true)}
        >
          <ExplorerIcon name="columns" />
        </button>
      </div>
    </li>
  );
}

function ExplorerCollectionState({
  state,
  error,
  empty,
  truncated,
  nextCursor,
  depth = 0,
  onRetry,
  onLoadMore,
}: {
  state: "idle" | "loading" | "loaded" | "error";
  error: string | null;
  empty: boolean;
  truncated: boolean;
  nextCursor?: string | null;
  depth?: number;
  onRetry(): void;
  onLoadMore(cursor: string): void;
}) {
  const { t } = useI18n();
  const style = explorerDepthStyle(depth);
  if (state === "idle") return null;
  if (state === "loading") {
    return <p className="workspace-explorer__state" style={style} role="status">{t("explorer.loading")}</p>;
  }
  if (state === "error") {
    return (
      <div className="workspace-explorer__state is-error" style={style} role="alert">
        <span title={error ?? undefined}>{error ?? t("explorer.loadFailed")}</span>
        <button type="button" onClick={onRetry}>{t("explorer.retryFromStart")}</button>
      </div>
    );
  }
  return (
    <>
      {empty && (
        <p className="workspace-explorer__state" style={style}>{t("explorer.noParquet")}</p>
      )}
      {nextCursor && (
        <button
          type="button"
          className="workspace-explorer__load-more"
          style={style}
          onClick={() => onLoadMore(nextCursor)}
        >
          {t("explorer.loadMore")}
        </button>
      )}
      {truncated && (
        <p className="workspace-explorer__state is-warning" style={style} role="note">
          {t("explorer.listingCapped")}
        </p>
      )}
    </>
  );
}

type ExplorerIconName =
  | "chevronDown"
  | "chevronRight"
  | "close"
  | "columns"
  | "duplicate"
  | "file"
  | "files"
  | "folder"
  | "plus"
  | "refresh";

function ExplorerIcon({ name }: { name: ExplorerIconName }) {
  const paths: Record<ExplorerIconName, string> = {
    chevronDown: "m5 8 3 3 3-3",
    chevronRight: "m7 5 3 3-3 3",
    close: "m5 5 6 6m0-6-6 6",
    columns: "M2.5 3.5h11v9h-11zm5.5 0v9",
    duplicate: "M5 5h7v7H5zm-2 4V3h6",
    file: "M4 2.5h5l3 3v8H4zm5 0v3h3",
    files: "M3 2.5h6l3 3v8H3zm6 0v3h3M5 7.5h5M5 10h5",
    folder: "M2.5 4.5h4l1.2 1.5h5.8v6.5h-11z",
    plus: "M8 3.5v9M3.5 8h9",
    refresh: "M12.5 5V2.8l-1.4 1.4A5 5 0 1 0 13 9M12.5 2.8H10",
  };
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
      <path d={paths[name]} fill="none" stroke="currentColor" strokeWidth="1.25" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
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

function sameSet(left: ReadonlySet<string>, right: ReadonlySet<string>) {
  return left.size === right.size && [...left].every((value) => right.has(value));
}

function explorerDepthStyle(depth: number) {
  return {
    "--explorer-indent": `${Math.min(5, Math.max(0, depth)) * 14}px`,
  } as CSSProperties;
}
