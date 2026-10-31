import { useContextMenu } from "../overlays/ContextMenu";
import { elementContextMenuAnchor, isContextMenuKey } from "../overlays/contextMenuModel";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
} from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type { Formatters } from "../../format";
import { cx } from "../../shared/classNames";
import { useObservedSize } from "../../shared/useObservedSize";
import type { BrowserEntry, BrowserOpenSelection } from "../../generated/wire/types";
import type { WorkspaceRootBinding } from "../../types";
import {
  STORAGE_BROWSER_ROOT,
  type StorageBrowserDirectoryKey,
  type StorageBrowserHandle,
  type StorageBrowserSelectMode,
} from "../../workbench/useStorageBrowser";
import { projectionStaleness } from "../../workbench/workspaceBrowserReducer";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";
import { formatIcon } from "../primitives/targetKindIcon";
import {
  flattenStorageBrowser,
  instantIso,
  noticeFact,
  rootKindLabel,
  rootSummaryFacts,
  storageBrowserOpensFiles,
  storageBrowserProtocol,
  STORAGE_BROWSER_ROW_HEIGHT,
  type StorageBrowserFact,
  type StorageBrowserProtocol,
  type StorageBrowserTreeRow,
} from "./storageBrowserRows";

/** The presentation state the Explorer keeps above the Dock host. */
export interface StorageBrowserTreePresentation {
  readonly scrollTop: number;
  readonly activeRowKey: string | null;
  setScrollTop(value: number): void;
  setActiveRowKey(value: string | null): void;
  setAnnouncement(value: string): void;
}

const OVERSCAN_PX = 224;

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/**
 * A fact in words: counts and times through the i18n formatters, reasons
 * translated. A time of another day carries its date; one no Date can hold
 * reads as unknown. `now` is injectable for tests.
 */
export function formatStorageBrowserFact(
  fact: StorageBrowserFact,
  t: Translate,
  formats: Formatters,
  now: number = Date.now(),
): string {
  const params: Record<string, string> = {};
  for (const [name, param] of Object.entries(fact.params ?? {})) {
    switch (param.kind) {
      case "count": params[name] = formats.number(param.value); break;
      case "time": {
        const iso = instantIso(param.unixMs);
        params[name] = iso === null
          ? t("storageBrowser.timeUnknown")
          : sameLocalDay(param.unixMs, now) ? formats.sourceTime(iso) : formats.sourceDateTime(iso);
        break;
      }
      case "text": params[name] = param.value; break;
      case "message": params[name] = t(param.key); break;
    }
  }
  return t(fact.message, params);
}

function sameLocalDay(left: number, right: number) {
  return new Date(left).toDateString() === new Date(right).toDateString();
}

/**
 * A Root's listing through the Storage Browser projection (ADR-0235): the
 * same header grammar as the Workspace Root, a one-line summary of what is
 * shown, and a virtualized tree of the retained windows. Opening a file is
 * the separate source-admission path's: a row hands `onOpenSelection` an
 * intention, and without it file rows are not activatable. A source that
 * cannot open files yet (SFTP, WP12) is never handed `onOpenSelection`.
 * `onShowConnections` shows the Window's Connections view, where a locked
 * vault is unlocked; a fact a locked vault stops offers it.
 */
export function StorageBrowserRootSection({
  root,
  browser,
  presentation,
  expanded,
  onToggle,
  onRemove,
  onOpenSelection,
  onShowConnections,
}: {
  root: WorkspaceRootBinding;
  browser: StorageBrowserHandle;
  presentation: StorageBrowserTreePresentation;
  expanded: boolean;
  onToggle(): void;
  onRemove(): void;
  onOpenSelection?(selection: BrowserOpenSelection): void;
  onShowConnections?(): void;
}) {
  const { t, formats } = useI18n();
  const protocol = storageBrowserProtocol(root);
  const rootDirectory = browser.snapshot.directories.get(STORAGE_BROWSER_ROOT);
  const notice = browser.snapshot.notice;
  const summary = notice
    ? formatStorageBrowserFact(noticeFact(notice), t, formats)
    : rootSummaryFacts(rootDirectory, protocol)
      .map((fact) => formatStorageBrowserFact(fact, t, formats)).join(" · ");
  const busy = rootDirectory?.phase === "observing"
    || (rootDirectory?.projection ? projectionStaleness(rootDirectory.projection) !== null : false);

  // Every notice is spoken, even when the same sentence repeats: the serial
  // changes with each one.
  const { setAnnouncement } = presentation;
  const noticeSerial = browser.snapshot.noticeSerial;
  useEffect(() => {
    if (notice) setAnnouncement(formatStorageBrowserFact(noticeFact(notice), t, formats));
  }, [formats, notice, noticeSerial, setAnnouncement, t]);

  return (
    <section className="workspace-explorer-root storage-browser-root" aria-busy={busy}>
      <header>
        <button
          type="button"
          className="workspace-explorer-root__toggle"
          aria-expanded={expanded}
          title={root.displayPath}
          onClick={onToggle}
        >
          <WorkbenchIcon name={expanded ? "chevronDown" : "chevron"} />
          <WorkbenchIcon name="folder" />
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
            disabled={root.removing || browser.snapshot.halted !== null}
            onClick={() => browser.refresh(STORAGE_BROWSER_ROOT)}
          >
            <WorkbenchIcon name="refresh" />
          </button>
          <button
            type="button"
            aria-label={t("explorer.removeRoot", { name: root.displayName })}
            title={t("explorer.removeRootHelp")}
            disabled={root.removing}
            onClick={onRemove}
          >
            <WorkbenchIcon name="close" />
          </button>
        </div>
      </header>
      {expanded && (
        <div className="workspace-explorer-root__contents storage-browser-root__contents">
          {summary !== "" && (
            <p
              className={cx("storage-browser-summary", notice && "is-notice")}
              title={summary}
            >{summary}</p>
          )}
          <StorageBrowserTree
            browser={browser}
            presentation={presentation}
            rootRemoving={root.removing}
            protocol={protocol}
            onOpenSelection={storageBrowserOpensFiles(root) ? onOpenSelection : undefined}
            onShowConnections={onShowConnections}
          />
        </div>
      )}
    </section>
  );
}

function StorageBrowserTree({
  browser,
  presentation,
  rootRemoving,
  protocol,
  onOpenSelection,
  onShowConnections,
}: {
  browser: StorageBrowserHandle;
  presentation: StorageBrowserTreePresentation;
  rootRemoving: boolean;
  protocol: StorageBrowserProtocol | undefined;
  onOpenSelection?(selection: BrowserOpenSelection): void;
  onShowConnections?(): void;
}) {
  const { t, formats } = useI18n();
  const showContextMenu = useContextMenu();
  const helpId = useId();
  const { scrollTop, activeRowKey, setScrollTop, setActiveRowKey } = presentation;
  const viewportRef = useRef<HTMLDivElement>(null);
  const { height: viewportHeight } = useObservedSize(viewportRef);
  const snapshot = browser.snapshot;
  const canShowConnections = onShowConnections !== undefined;
  const rows = useMemo(
    () => flattenStorageBrowser(snapshot, 1, { protocol, canShowConnections }),
    [canShowConnections, protocol, snapshot],
  );
  const geometry = useMemo(() => rowGeometry(rows), [rows]);
  const rowIndex = useMemo(() => new Map(rows.map((row, index) => [row.key, index])), [rows]);
  const activeIndex = activeRowKey === null ? -1 : rowIndex.get(activeRowKey) ?? -1;
  const start = lowerBound(geometry.offsets, Math.max(0, scrollTop - OVERSCAN_PX));
  const end = Math.min(rows.length, lowerBound(geometry.offsets, scrollTop + viewportHeight + OVERSCAN_PX) + 1);
  const visibleIndexes = useMemo(() => {
    const indexes = Array.from({ length: Math.max(0, end - start) }, (_, index) => start + index);
    // The roving-focus owner stays mounted wherever scrolling carried it.
    if (activeIndex >= 0 && (activeIndex < start || activeIndex >= end)) {
      indexes.push(activeIndex);
      indexes.sort((left, right) => left - right);
    }
    return indexes;
  }, [activeIndex, end, start]);
  const halted = snapshot.halted !== null;
  const fallbackStop = activeIndex >= 0 ? -1 : findFocusable(rows, 0, 1);
  // The controller's intents are stable across snapshots; effects key on them.
  const { setVisibleDirectories, focusEntry } = browser;

  // The listings with rows on screen; their interest outranks merely expanded ones.
  const visibleDirectories = useMemo(() => {
    const keys = new Set<StorageBrowserDirectoryKey>();
    for (let index = start; index < end; index += 1) keys.add(rows[index].directoryKey);
    return [...keys].sort().join("\n");
  }, [end, rows, start]);
  useEffect(() => {
    if (viewportHeight === 0) return;
    setVisibleDirectories(visibleDirectories === "" ? [] : visibleDirectories.split("\n"));
  }, [setVisibleDirectories, viewportHeight, visibleDirectories]);

  // The focused entry is pinned in its listing; a status or action row pins nothing.
  const activeRow = activeIndex >= 0 ? rows[activeIndex] : null;
  const focusDirectory = activeRow?.kind === "entry" ? activeRow.directoryKey : null;
  const focusDisplayId = activeRow?.kind === "entry" ? activeRow.entry.displayId : null;
  useEffect(() => {
    focusEntry(focusDirectory !== null && focusDisplayId !== null
      ? { directoryKey: focusDirectory, displayId: focusDisplayId }
      : null);
  }, [focusEntry, focusDirectory, focusDisplayId]);

  // A hidden Dock frame resets its scroll; the retained place is given back.
  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport || scrollTop === 0 || viewport.scrollTop !== 0) return;
    viewport.scrollTop = scrollTop;
  });

  // Rows arriving or leaving above the reader keep the row at the top of the
  // viewport where it was, for as long as that row is retained. Only a new
  // set of rows moves the scroll; the reader's own scrolling just re-anchors.
  const scrollAnchorRef = useRef<{ key: string; offset: number } | null>(null);
  const anchoredRowsRef = useRef(rows);
  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    const anchor = scrollAnchorRef.current;
    if (anchoredRowsRef.current !== rows && viewport && anchor && viewport.clientHeight > 0) {
      const index = rowIndex.get(anchor.key);
      if (index !== undefined) {
        const target = Math.max(0, geometry.offsets[index] - anchor.offset);
        if (Math.abs(viewport.scrollTop - target) >= 1) {
          viewport.scrollTop = target;
          setScrollTop(viewport.scrollTop);
        }
      }
    }
    anchoredRowsRef.current = rows;
    scrollAnchorRef.current = scrollAnchorAt(rows, geometry.offsets, viewport?.scrollTop ?? scrollTop);
  }, [geometry, rowIndex, rows, scrollTop, setScrollTop]);

  // Where the roving owner last sat, and whether the reader was in the tree:
  // a row removed under a keyboard user drops DOM focus with no blur.
  const lastFocusedIndexRef = useRef(0);
  const focusWithinRef = useRef(false);
  if (activeIndex >= 0) lastFocusedIndexRef.current = activeIndex;

  useEffect(() => {
    if (rows.length === 0) {
      setActiveRowKey(null);
      return;
    }
    if (activeIndex >= 0 && isFocusable(rows[activeIndex])) return;
    // The owner's row left: hand focus to the nearest surviving row. The
    // controller's notice says why the row went away.
    const previous = Math.min(lastFocusedIndexRef.current, rows.length - 1);
    const backwards = findFocusable(rows, previous, -1);
    const recovered = backwards >= 0 ? backwards : findFocusable(rows, previous, 1);
    if (recovered < 0) focusWithinRef.current = false;
    setActiveRowKey(recovered >= 0 ? rows[recovered].key : null);
  }, [activeIndex, rows, setActiveRowKey]);

  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport || activeIndex < 0) return;
    const orphaned = document.activeElement === null || document.activeElement === document.body;
    if (!viewport.contains(document.activeElement) && !(focusWithinRef.current && orphaned)) return;
    const target = viewport.querySelector<HTMLElement>(`[data-storage-row-index="${activeIndex}"]`);
    if (!target || target === document.activeElement) return;
    target.focus({ preventScroll: true });
  }, [activeIndex]);

  const scrollIntoView = (index: number) => {
    const viewport = viewportRef.current;
    if (!viewport) return;
    const top = geometry.offsets[index];
    const bottom = top + rows[index].height;
    if (top < viewport.scrollTop) viewport.scrollTop = top;
    else if (bottom > viewport.scrollTop + viewport.clientHeight) {
      viewport.scrollTop = Math.max(0, bottom - viewport.clientHeight);
    }
    setScrollTop(viewport.scrollTop);
  };

  const selectRow = (row: StorageBrowserTreeRow, mode: StorageBrowserSelectMode) => {
    if (row.kind === "entry") browser.select(row.directoryKey, row.entry.displayId, mode);
  };

  const moveFocus = (requested: number, direction: -1 | 1, extend: boolean) => {
    const forward = findFocusable(rows, requested, direction);
    const index = forward >= 0 ? forward : findFocusable(rows, requested, direction === 1 ? -1 : 1);
    if (index < 0) return;
    const row = rows[index];
    setActiveRowKey(row.key);
    scrollIntoView(index);
    // Moving through a listing moves its selection, as Code-OSS's tree
    // does; Shift extends it from its anchor within the same listing.
    const anchorRow = activeIndex >= 0 ? rows[activeIndex] : null;
    if (extend && row.kind === "entry" && anchorRow?.kind === "entry" && anchorRow.directoryKey === row.directoryKey) {
      selectRow(row, "extend");
    } else if (!extend) selectRow(row, "replace");
  };

  const openRow = (row: StorageBrowserTreeRow) => {
    if (row.kind !== "entry" || row.entry.recognition.kind !== "candidates" || !onOpenSelection) return;
    const selection = browser.openSelection(row.directoryKey, row.entry.displayId);
    if (selection) onOpenSelection(selection);
  };

  const handleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (isContextMenuKey(event) && activeIndex >= 0) {
      const row = rows[activeIndex];
      if (row.kind === "entry" && row.entry.recognition.kind === "candidates" && onOpenSelection && event.target instanceof HTMLElement) {
        const target = event.target;
        showContextMenu({ label: t("contextMenu.explorerAria", { name: row.entry.name.display }),
          anchor: elementContextMenuAnchor(target), selectFirst: true, returnFocusTo: () => target,
          entries: [{ kind: "action", id: "storageBrowser.open", label: t("contextMenu.open"), run: () => openRow(row) }],
        });
        event.preventDefault(); event.stopPropagation(); return;
      }
    }
    if (activeIndex < 0) return;
    const row = rows[activeIndex];
    const rowsPerPage = Math.max(1, Math.floor(viewportHeight / STORAGE_BROWSER_ROW_HEIGHT) - 1);
    const extend = event.shiftKey;
    switch (event.key) {
      case "ArrowDown": moveFocus(activeIndex + 1, 1, extend); break;
      case "ArrowUp": moveFocus(activeIndex - 1, -1, extend); break;
      case "PageDown": moveFocus(activeIndex + rowsPerPage, 1, extend); break;
      case "PageUp": moveFocus(activeIndex - rowsPerPage, -1, extend); break;
      case "Home": moveFocus(0, 1, extend); break;
      case "End": moveFocus(rows.length - 1, -1, extend); break;
      case "ArrowRight":
        if (row.kind !== "entry" || row.childKey === null) return;
        if (!row.expanded) browser.toggleDirectory(row.directoryKey, row.entry.displayId);
        else moveFocus(activeIndex + 1, 1, false);
        break;
      case "ArrowLeft": {
        if (row.kind === "entry" && row.childKey !== null && row.expanded) {
          browser.toggleDirectory(row.directoryKey, row.entry.displayId);
          break;
        }
        const parent = findParent(rows, activeIndex);
        if (parent >= 0) moveFocus(parent, -1, false);
        break;
      }
      case " ":
        if (row.kind !== "entry") return;
        selectRow(row, event.ctrlKey || event.metaKey ? "toggle" : "replace");
        break;
      case "Enter":
        if (row.kind !== "entry") return;
        if (row.childKey !== null) browser.toggleDirectory(row.directoryKey, row.entry.displayId);
        else openRow(row);
        break;
      default:
        return;
    }
    event.preventDefault();
  };

  const clickEntry = (event: ReactMouseEvent, row: Extract<StorageBrowserTreeRow, { kind: "entry" }>) => {
    setActiveRowKey(row.key);
    if (event.shiftKey) {
      selectRow(row, "extend");
      return;
    }
    if (event.metaKey || event.ctrlKey) {
      selectRow(row, "toggle");
      return;
    }
    selectRow(row, "replace");
    if (row.childKey !== null) browser.toggleDirectory(row.directoryKey, row.entry.displayId);
  };

  const runAction = (row: Extract<StorageBrowserTreeRow, { kind: "action" }>) => {
    if (row.busy || halted) return;
    switch (row.action) {
      case "showMore": browser.showMore(row.directoryKey); break;
      case "showEarlier": browser.showEarlier(row.directoryKey); break;
      case "retry": browser.retry(row.directoryKey); break;
      case "reconnect": browser.reconnect(); break;
      case "openConnections": onShowConnections?.(); break;
    }
  };

  return (
    <div
      className="workspace-explorer-tree storage-browser-tree"
      ref={viewportRef}
      role="tree"
      aria-label={t("storageBrowser.treeLabel")}
      aria-multiselectable="true"
      aria-describedby={helpId}
      onKeyDown={handleKeyDown}
      onFocus={() => { focusWithinRef.current = true; }}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) focusWithinRef.current = false;
      }}
      onScroll={(event) => {
        // A hidden Dock frame reports no layout and resets its own scroll.
        if (event.currentTarget.clientHeight === 0) return;
        setScrollTop(event.currentTarget.scrollTop);
      }}
    >
      <span className="visually-hidden" id={helpId}>{t("storageBrowser.keyboardHelp")}</span>
      <div className="workspace-explorer-tree__spacer" role="presentation" style={{ height: geometry.totalHeight }}>
        {visibleIndexes.map((index) => {
          const row = rows[index];
          const style = {
            height: row.height,
            transform: `translateY(${geometry.offsets[index]}px)`,
            "--explorer-indent": `${Math.min(5, Math.max(0, row.depth)) * 8}px`,
          } as CSSProperties;
          // Until the recovery effect names an owner, the first stop is the tree's.
          const tabIndex = (activeIndex >= 0 ? activeIndex === index : index === fallbackStop) ? 0 : -1;
          if (row.kind === "entry") {
            return (
              <StorageBrowserEntryRow
                key={row.key}
                row={row}
                index={index}
                style={style}
                tabIndex={tabIndex}
                disabled={rootRemoving}
                openable={Boolean(onOpenSelection) && row.entry.recognition.kind === "candidates"}
                t={t}
                formats={formats}
                onFocus={() => setActiveRowKey(row.key)}
                onClick={(event) => clickEntry(event, row)}
                onOpen={() => openRow(row)}
              />
            );
          }
          if (row.kind === "action") {
            return (
              <div
                key={row.key}
                className="workspace-explorer-tree__row workspace-explorer-tree__state-row"
                role="treeitem"
                aria-level={row.depth + 1}
                style={style}
              >
                {row.failure ? (
                  <div className="workspace-explorer__state is-error" role="alert">
                    <span title={formatStorageBrowserFact(row.failure, t, formats)}>
                      {formatStorageBrowserFact(row.failure, t, formats)}
                    </span>
                    <div className="workspace-explorer__state-actions">
                      <button
                        type="button"
                        data-storage-row-index={index}
                        tabIndex={tabIndex}
                        disabled={halted}
                        onFocus={() => setActiveRowKey(row.key)}
                        onClick={() => runAction(row)}
                      >{formatStorageBrowserFact(row.label, t, formats)}</button>
                    </div>
                  </div>
                ) : (
                  // Busy, not disabled: disabling the control a reader is
                  // standing on hands their focus to the document.
                  <button
                    type="button"
                    className="workspace-explorer__load-more"
                    data-storage-row-index={index}
                    tabIndex={tabIndex}
                    aria-disabled={row.busy || halted || undefined}
                    aria-busy={row.busy || undefined}
                    aria-description={row.label.detail ? formatStorageBrowserFact(row.label.detail, t, formats) : undefined}
                    title={row.label.detail ? formatStorageBrowserFact(row.label.detail, t, formats) : undefined}
                    onFocus={() => setActiveRowKey(row.key)}
                    onClick={() => runAction(row)}
                  >
                    {row.busy ? t("explorer.loadingMore") : formatStorageBrowserFact(row.label, t, formats)}
                  </button>
                )}
              </div>
            );
          }
          const text = formatStorageBrowserFact(row.fact, t, formats);
          const detail = row.fact.detail ? formatStorageBrowserFact(row.fact.detail, t, formats) : null;
          const focusable = isFocusable(row);
          return (
            <div
              key={row.key}
              className="workspace-explorer-tree__row workspace-explorer-tree__state-row"
              role="treeitem"
              aria-level={row.depth + 1}
              aria-disabled={focusable ? undefined : "true"}
              style={style}
            >
              <p
                className={cx(
                  "workspace-explorer__state",
                  row.fact.tone === "warning" && "is-warning",
                  row.fact.tone === "error" && "is-warning storage-browser-note--error",
                )}
                role={row.progress ? "status" : "note"}
                title={detail ? `${text}\n${detail}` : text}
                data-storage-row-index={focusable ? index : undefined}
                tabIndex={focusable ? tabIndex : undefined}
                onFocus={focusable ? () => setActiveRowKey(row.key) : undefined}
              >
                {text}
                {detail && <span className="visually-hidden"> {detail}</span>}
              </p>
            </div>
          );
        })}
      </div>
    </div>
  );
}

function StorageBrowserEntryRow({
  row,
  index,
  style,
  tabIndex,
  disabled,
  openable,
  t,
  formats,
  onFocus,
  onClick,
  onOpen,
}: {
  row: Extract<StorageBrowserTreeRow, { kind: "entry" }>;
  index: number;
  style: CSSProperties;
  tabIndex: number;
  disabled: boolean;
  openable: boolean;
  t: Translate;
  formats: Formatters;
  onFocus(): void;
  onClick(event: ReactMouseEvent): void;
  onOpen(): void;
}) {
  const { entry } = row;
  const directory = row.childKey !== null || row.unresolvedDirectory;
  const description = entryDescription(entry, t, formats);
  return (
    <div
      className="workspace-explorer-tree__row"
      role="treeitem"
      aria-level={row.depth + 1}
      aria-posinset={row.posInSet}
      aria-setsize={row.setSize}
      aria-expanded={row.childKey !== null ? row.expanded : undefined}
      aria-selected={row.selected}
      style={style}
    >
      <button
        type="button"
        className={cx(
          "workspace-explorer-entry",
          directory ? "is-directory" : "is-file",
          row.selected && "is-selected",
        )}
        aria-expanded={row.childKey !== null ? row.expanded : undefined}
        aria-disabled={row.unresolvedDirectory || undefined}
        aria-description={description}
        aria-keyshortcuts={openable ? "Shift+F10" : undefined}
        title={`${entry.name.display}\n${description}`}
        disabled={disabled}
        data-storage-row-index={index}
        tabIndex={tabIndex}
        onFocus={onFocus}
        onClick={onClick}
        onDoubleClick={openable ? onOpen : undefined}
      >
        {directory
          ? <WorkbenchIcon name={row.expanded ? "chevronDown" : "chevron"} />
          : <span className="workspace-explorer-entry__spacer" aria-hidden="true" />}
        <WorkbenchIcon name={entryIcon(entry)} />
        <span className="workspace-explorer-entry__label">
          <span className="workspace-explorer-entry__name">{entry.name.display}</span>
        </span>
        <EntryRecognition entry={entry} t={t} />
      </button>
    </div>
  );
}

function EntryRecognition({ entry, t }: { entry: BrowserEntry; t: Translate }) {
  if (entry.recognition.kind === "checking") {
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
  if (entry.recognition.kind === "unavailable") {
    return (
      <span
        className="workspace-explorer-entry__recognition is-unavailable"
        title={t("explorer.recognitionUnavailable")}
        aria-label={t("explorer.recognitionUnavailable")}
      >!</span>
    );
  }
  return null;
}

const KIND_MESSAGES: Record<BrowserEntry["kind"], MessageKey> = {
  file: "storageBrowser.kind.file",
  directory: "storageBrowser.kind.directory",
  prefix: "storageBrowser.kind.prefix",
  symlink: "storageBrowser.kind.symlink",
  unknown: "storageBrowser.kind.unknown",
  unsupported: "storageBrowser.kind.unsupported",
};

/** The row's kind and whatever metadata native observed; nothing is invented for an absent field. */
function entryDescription(entry: BrowserEntry, t: Translate, formats: Formatters): string {
  const parts = [t(KIND_MESSAGES[entry.kind])];
  if (entry.size !== undefined) parts.push(formats.bytes(entry.size));
  if (entry.modified) {
    // Outside a Date's range the modification time is left out, not thrown.
    const iso = instantIso(entry.modified.unixSeconds * 1000 + Math.floor(entry.modified.nanoseconds / 1_000_000));
    if (iso !== null) parts.push(t("storageBrowser.modified", { time: formats.sourceDateTime(iso) }));
  }
  if ((entry.kind === "directory" || entry.kind === "prefix") && entry.directoryBindingEpoch === undefined) {
    parts.push(t("storageBrowser.unresolvedDirectory"));
  }
  return parts.join(" · ");
}

function entryIcon(entry: BrowserEntry): WorkbenchIconName {
  if (entry.kind === "directory" || entry.kind === "prefix") return "folder";
  if (entry.recognition.kind === "candidates") return formatIcon(entry.recognition.candidates[0].formatId);
  return "dataFile";
}

/** Rows a reader can act on, or must be able to reach to be told a limit. */
function isFocusable(row: StorageBrowserTreeRow) {
  if (row.kind === "note") return !row.progress && row.fact.tone !== "info";
  return true;
}

function findFocusable(rows: readonly StorageBrowserTreeRow[], requested: number, direction: -1 | 1) {
  for (let index = Math.max(0, Math.min(rows.length - 1, requested)); index >= 0 && index < rows.length;
    index += direction) {
    if (isFocusable(rows[index])) return index;
  }
  return -1;
}

function findParent(rows: readonly StorageBrowserTreeRow[], index: number) {
  const depth = rows[index].depth;
  for (let candidate = index - 1; candidate >= 0; candidate -= 1) {
    const row = rows[candidate];
    if (row.kind === "entry" && row.depth < depth) return candidate;
  }
  return -1;
}

function rowGeometry(rows: readonly StorageBrowserTreeRow[]) {
  const offsets: number[] = [];
  let totalHeight = 0;
  for (const row of rows) {
    offsets.push(totalHeight);
    totalHeight += row.height;
  }
  return { offsets, totalHeight };
}

/** The last row starting at or before `target`, as the legacy tree computes its window. */
function lowerBound(offsets: readonly number[], target: number) {
  let low = 0;
  let high = offsets.length;
  while (low < high) {
    const middle = Math.floor((low + high) / 2);
    if (offsets[middle] < target) low = middle + 1;
    else high = middle;
  }
  return Math.max(0, low - 1);
}

/** The row at the top of the viewport and how far into it the viewport starts. */
function scrollAnchorAt(rows: readonly StorageBrowserTreeRow[], offsets: readonly number[], scrollTop: number) {
  if (rows.length === 0) return null;
  let index = lowerBound(offsets, scrollTop);
  if (offsets[index] + rows[index].height <= scrollTop && index + 1 < rows.length) index += 1;
  return { key: rows[index].key, offset: offsets[index] - scrollTop };
}
