import { useContextMenu } from "../overlays/ContextMenu";
import { elementContextMenuAnchor, isContextMenuKey, pointerContextMenuAnchor, type ContextMenuAnchor, type ContextMenuEntry } from "../overlays/contextMenuModel";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type DragEvent as ReactDragEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
} from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type { Formatters } from "../../format";
import { cx } from "../../shared/classNames";
import { storageBrowserFirstWindowPerformance } from "../../performance/storageBrowserPerformance";
import { useObservedSize } from "../../shared/useObservedSize";
import type { BrowserEntry, BrowserLayoutHint, BrowserOpenSelection } from "../../generated/wire/types";
import type { StorageBrowserOpenOptions, WorkspaceRootBinding } from "../../types";
import { targetKindOfFormat } from "../../formats/frontend/catalog";
import { formatLabelKey, remoteRangeFileFormats } from "../../formats/frontend/targetPresentation";
import { beginWorkspaceEntryDrag, type WorkspaceEntryDragPayload } from "../workbench/DocumentTabSplitDrag";
import { storageBrowserEntryContextMenuEntries } from "./explorerContextMenu";
import {
  STORAGE_BROWSER_ROOT,
  type StorageBrowserDirectoryKey,
  type StorageBrowserHandle,
  type StorageBrowserSelectMode,
} from "../../workbench/useStorageBrowser";
import { projectionStaleness } from "../../workbench/workspaceBrowserReducer";
import { isHostRangeTransport } from "../../workbench/sourceAccessPresentation";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";
import { formatIcon } from "../primitives/targetKindIcon";
import {
  flattenStorageBrowser,
  committedLayoutHint,
  layoutHintFacts,
  instantIso,
  noticeFact,
  rootKindLabel,
  rootSummaryFacts,
  storageBrowserOpensFiles,
  storageBrowserFileAction,
  storageBrowserCopyServer,
  storageBrowserProtocol,
  storageBrowserShowsLayoutHints,
  STORAGE_BROWSER_ROW_HEIGHT,
  type StorageBrowserFact,
  type StorageBrowserProtocol,
  type StorageBrowserTreeRow,
  type StorageBrowserFileAction,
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
// Preserve the previous Explorer's trailing icon/control allowance.
const ROW_TRAILING_RESERVE_PX = 76;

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
      case "bytes": params[name] = formats.bytes(param.value); break;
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
 * cannot open files is never handed `onOpenSelection`. Open Copy echoes the
 * Root's displayed cap; native still checks its current profile and authority.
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
  onEntryDragStart,
  onEntryDragEnd,
  onShowConnections,
}: {
  root: WorkspaceRootBinding;
  browser: StorageBrowserHandle;
  presentation: StorageBrowserTreePresentation;
  expanded: boolean;
  onToggle(): void;
  onRemove(): void;
  onOpenSelection?(selection: BrowserOpenSelection, options?: StorageBrowserOpenOptions): void;
  onEntryDragStart?(payload: WorkspaceEntryDragPayload): void;
  onEntryDragEnd?(): void;
  onShowConnections?(): void;
}) {
  const { t, formats } = useI18n();
  const protocol = storageBrowserProtocol(root);
  const rootDirectory = browser.snapshot.directories.get(STORAGE_BROWSER_ROOT);
  const layoutHint = expanded && storageBrowserShowsLayoutHints(root) ? committedLayoutHint(rootDirectory) : undefined;
  const layoutDescription = layoutHint ? describeLayoutHint(layoutHint, t, formats) : "";
  const notice = browser.snapshot.notice;
  const observationSummary = notice
    ? formatStorageBrowserFact(noticeFact(notice), t, formats)
    : rootSummaryFacts(rootDirectory, protocol, root.remote?.fileOpen)
      .map((fact) => formatStorageBrowserFact(fact, t, formats)).join(" · ");
  const summary = [observationSummary, layoutDescription].filter(Boolean).join(" · ");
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
          title={layoutDescription ? `${root.displayPath}\n${layoutDescription}` : root.displayPath}
          aria-description={layoutDescription || undefined}
          onClick={onToggle}
        >
          <WorkbenchIcon name={expanded ? "chevronDown" : "chevron"} />
          <WorkbenchIcon name="folder" />
          <span className="storage-browser-root__label">
            <strong>{root.displayName}</strong>
            {layoutHint && <LayoutHintMark hint={layoutHint} description={layoutDescription} />}
          </span>
        </button>
        <span className={cx("workspace-explorer-root__kind", root.remote?.transport === "httpCleartext" && "is-warning")}
          title={root.remote?.transport === "httpCleartext" ? t("connections.cleartextMessage") : undefined}>
          {t(rootKindLabel(root))}
        </span>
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
            root={root}
            protocol={protocol}
            onOpenSelection={storageBrowserOpensFiles(root) ? onOpenSelection : undefined}
            onEntryDragStart={onEntryDragStart}
            onEntryDragEnd={onEntryDragEnd}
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
  root,
  protocol,
  onOpenSelection,
  onEntryDragStart,
  onEntryDragEnd,
  onShowConnections,
}: {
  browser: StorageBrowserHandle;
  presentation: StorageBrowserTreePresentation;
  rootRemoving: boolean;
  root: WorkspaceRootBinding;
  protocol: StorageBrowserProtocol | undefined;
  onOpenSelection?(selection: BrowserOpenSelection, options?: StorageBrowserOpenOptions): void;
  onEntryDragStart?(payload: WorkspaceEntryDragPayload): void;
  onEntryDragEnd?(): void;
  onShowConnections?(): void;
}) {
  const { t, formats } = useI18n();
  const showContextMenu = useContextMenu();
  const helpId = useId();
  const { scrollTop, activeRowKey, setScrollTop, setActiveRowKey } = presentation;
  const viewportRef = useRef<HTMLDivElement>(null);
  const { height: viewportHeight } = useObservedSize(viewportRef);
  const snapshot = browser.snapshot;
  const copyActive = snapshot.directories.get(STORAGE_BROWSER_ROOT)?.projection?.status?.root.kind === "active";
  const canOpen = onOpenSelection !== undefined;
  const canShowConnections = onShowConnections !== undefined;
  const layoutHints = storageBrowserShowsLayoutHints(root);
  const rows = useMemo(
    () => flattenStorageBrowser(snapshot, 1, { protocol, canShowConnections, layoutHints }).map((row) => {
      if (row.kind !== "entry" || !canOpen) return row;
      const action = storageBrowserFileAction(root, row.entry);
      return action?.kind === "copy" && copyActive ? { ...row, height: action.description && action.disabledReason ? 62 : 44 } : row;
    }),
    [canOpen, canShowConnections, copyActive, layoutHints, protocol, root, snapshot],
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
  const widestRef = useRef(0);
  const measuredRootRef = useRef(root.rootId);
  const [contentWidth, setContentWidth] = useState(0);
  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport) return;
    const rootChanged = measuredRootRef.current !== root.rootId;
    measuredRootRef.current = root.rootId;
    const contentLeft = viewport.getBoundingClientRect().left - viewport.scrollLeft;
    const range = document.createRange();
    let widest = rootChanged ? 0 : widestRef.current;
    // Only mounted rows are measured. A Range reads the text's intrinsic
    // geometry even while clipped, without growing from its stretched label.
    for (const label of viewport.querySelectorAll<HTMLElement>(".workspace-explorer-entry__name")) {
      range.selectNodeContents(label);
      const right = range.getBoundingClientRect().right;
      if (right === 0) continue;
      widest = Math.max(widest, Math.ceil(right - contentLeft + ROW_TRAILING_RESERVE_PX));
    }
    if (!rootChanged && widest === widestRef.current) return;
    widestRef.current = widest;
    setContentWidth(widest);
  }, [root.rootId, rows, visibleIndexes, viewportHeight]);
  const firstWindowProjection = snapshot.directories.get(STORAGE_BROWSER_ROOT)?.projection;
  const firstWindowView = firstWindowProjection?.view;
  const firstWindowReady = firstWindowProjection?.status?.root.kind === "active"
    && firstWindowProjection.status.freshness.state.kind === "observed";
  const hasVisibleRootEntries = viewportHeight > 0 && visibleIndexes.some(index => {
    const row = rows[index];
    return row.kind === "entry" && row.directoryKey === STORAGE_BROWSER_ROOT
      && geometry.offsets[index] < scrollTop + viewportHeight
      && geometry.offsets[index] + row.height > scrollTop;
  });
  useLayoutEffect(() => {
    if (!firstWindowView || !firstWindowReady || rootRemoving || snapshot.halted !== null || (viewportRef.current?.clientHeight ?? 0) <= 0) return;
    try { return storageBrowserFirstWindowPerformance.committed(firstWindowView, hasVisibleRootEntries); }
    catch { return; /* Diagnostics cannot refuse a committed Explorer tree. */ }
  }, [firstWindowView, firstWindowReady, hasVisibleRootEntries, viewportHeight, rootRemoving, snapshot.halted]);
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
    // Selection republishes the controller snapshot in this same gesture.
    // Anchor at the keyboard's new position before those rows arrive, so the
    // retained-row anchoring effect does not restore the previous viewport.
    scrollAnchorRef.current = scrollAnchorAt(rows, geometry.offsets, viewport.scrollTop);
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

  const openOptions = (entry: BrowserEntry, action: StorageBrowserFileAction): StorageBrowserOpenOptions => {
    const formatId = action.formatId ?? (entry.recognition.kind === "candidates" ? entry.recognition.candidates[0]?.formatId : undefined);
    return { sourceName: entry.name.display,
      ...(formatId === undefined ? {} : { targetKind: targetKindOfFormat(formatId) }),
      ...(action.copy ? { copy: action.copy, copyServer: storageBrowserCopyServer(root) } : {}) };
  };
  const openRow = (row: StorageBrowserTreeRow) => {
    if (row.kind !== "entry" || !onOpenSelection || rootRemoving || halted) return;
    const action = storageBrowserFileAction(root, row.entry);
    if (!action || action.disabled || (action.kind === "copy" && !copyActive)) return;
    const selection = browser.openSelection(row.directoryKey, row.entry.displayId);
    if (selection) onOpenSelection(selection, openOptions(row.entry, action));
  };

  const openMenu = (row: Extract<StorageBrowserTreeRow, { kind: "entry" }>, anchor: ContextMenuAnchor,
    target: HTMLElement, keyboard = false) => {
    if (!onOpenSelection) return false;
    const offered = storageBrowserFileAction(root, row.entry);
    const action = offered?.kind === "copy" && !copyActive ? null : offered;
    const description = actionDescription(action, t, formats);
    const entries: ContextMenuEntry[] = storageBrowserEntryContextMenuEntries({ action, unavailable: rootRemoving || halted, description,
      onOpen: () => openRow(row), t });
    if (isHostRangeTransport(root.remote?.transport) && storageBrowserOpensFiles(root) && row.entry.kind === "file") {
      const choices: ContextMenuEntry[] = remoteRangeFileFormats().flatMap((manifest) => {
        const label = formatLabelKey(manifest.formatId);
        return label === null ? [] : [{ kind: "action", id: `storageBrowser.openAs.${manifest.formatId}`, label: t(label), run() {
          if (rootRemoving || halted) return;
          const selection = browser.openSelection(row.directoryKey, row.entry.displayId);
          if (selection) onOpenSelection(selection, { sourceName: row.entry.name.display,
            targetKind: manifest.targetKind, explicitFormatId: manifest.formatId });
        } }];
      });
      if (choices.length > 0) entries.push({ kind: "submenu", id: "storageBrowser.openAs", label: t("contextMenu.openAs"),
        enabled: !rootRemoving && !halted, entries: choices });
    }
    if (entries.length === 0) return false;
    showContextMenu({ label: t("contextMenu.explorerAria", { name: row.entry.name.display }),
      anchor, selectFirst: keyboard, returnFocusTo: () => target, entries });
    return true;
  };

  const handleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (isContextMenuKey(event) && activeIndex >= 0) {
      const row = rows[activeIndex];
      if (row.kind === "entry" && event.target instanceof HTMLElement) {
        const target = event.target;
        if (openMenu(row, elementContextMenuAnchor(target), target, true)) {
          event.preventDefault(); event.stopPropagation(); return;
        }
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
      <div className="workspace-explorer-tree__spacer" role="presentation" style={{ height: geometry.totalHeight, width: "100%", minWidth: contentWidth }}>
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
            const offered = onOpenSelection ? storageBrowserFileAction(root, row.entry) : null;
            const action = offered?.kind === "copy" && !copyActive ? null : offered;
            return (
              <StorageBrowserEntryRow
                key={row.key}
                row={row}
                index={index}
                style={style}
                tabIndex={tabIndex}
                disabled={rootRemoving}
                action={action}
                t={t}
                formats={formats}
                onFocus={() => setActiveRowKey(row.key)}
                onClick={(event) => clickEntry(event, row)}
                onOpen={() => openRow(row)}
                onContextMenu={(event) => {
                  if (openMenu(row, pointerContextMenuAnchor(event), event.currentTarget.querySelector("button") ?? event.currentTarget)) {
                    event.preventDefault(); event.stopPropagation();
                  }
                }}
                onDragStart={(event) => {
                  if (!action || action.disabled || halted || rootRemoving) { event.preventDefault(); return; }
                  const selection = browser.openSelection(row.directoryKey, row.entry.displayId);
                  if (!selection) { event.preventDefault(); return; }
                  const payload: WorkspaceEntryDragPayload = { rootId: root.rootId, entryId: row.entry.displayId,
                    storageOpen: { selection, options: openOptions(row.entry, action) } };
                  beginWorkspaceEntryDrag(event, payload);
                  onEntryDragStart?.(payload);
                }}
                onDragEnd={onEntryDragEnd}
                openDisabled={halted}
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
  action,
  openDisabled,
  t,
  formats,
  onFocus,
  onClick,
  onOpen,
  onContextMenu,
  onDragStart,
  onDragEnd,
}: {
  row: Extract<StorageBrowserTreeRow, { kind: "entry" }>;
  index: number;
  style: CSSProperties;
  tabIndex: number;
  disabled: boolean;
  action: StorageBrowserFileAction | null;
  openDisabled: boolean;
  t: Translate;
  formats: Formatters;
  onFocus(): void;
  onClick(event: ReactMouseEvent): void;
  onOpen(): void;
  onContextMenu(event: ReactMouseEvent<HTMLElement>): void;
  onDragStart(event: ReactDragEvent<HTMLButtonElement>): void;
  onDragEnd?(): void;
}) {
  const { entry } = row;
  const directory = row.childKey !== null || row.unresolvedDirectory;
  const copy = action?.kind === "copy";
  const openable = action !== null && !action.disabled && !openDisabled;
  const copyDescription = actionDescription(action, t, formats);
  const layoutDescription = row.layoutHint ? describeLayoutHint(row.layoutHint, t, formats) : "";
  const description = [entryDescription(entry, t, formats, !copy || !action.disabled), copyDescription, layoutDescription].filter(Boolean).join(" · ");
  const descriptionId = useId();
  return (
    <div
      className={cx("workspace-explorer-tree__row", copy && "storage-browser-copy-entry")}
      role="treeitem"
      aria-level={row.depth + 1}
      aria-posinset={row.posInSet}
      aria-setsize={row.setSize}
      aria-expanded={row.childKey !== null ? row.expanded : undefined}
      aria-selected={row.selected}
      style={style}
      onContextMenu={onContextMenu}
    >
      <button
        type="button"
        className={cx(
          "workspace-explorer-entry",
          directory ? "is-directory" : "is-file",
          row.selected && "is-selected",
        )}
        aria-expanded={row.childKey !== null ? row.expanded : undefined}
        aria-disabled={row.unresolvedDirectory || (action !== null && !openable) || undefined}
        aria-description={description}
        aria-keyshortcuts={action ? "Shift+F10" : undefined}
        title={`${entry.name.display}\n${description}`}
        disabled={disabled}
        data-storage-row-index={index}
        tabIndex={tabIndex}
        onFocus={onFocus}
        onClick={onClick}
        onDoubleClick={openable ? onOpen : undefined}
        draggable={copy && openable && !disabled}
        onDragStart={onDragStart}
        onDragEnd={onDragEnd}
      >
        {directory
          ? <WorkbenchIcon name={row.expanded ? "chevronDown" : "chevron"} />
          : <span className="workspace-explorer-entry__spacer" aria-hidden="true" />}
        <WorkbenchIcon name={entryIcon(entry)} />
        <span className="workspace-explorer-entry__label">
          <span className="workspace-explorer-entry__name">{entry.name.display}</span>
          {(entry.kind === "hdfsErasureCoded" || entry.kind === "hdfsEncryptionZone") && (
            <span className="storage-browser-layout-caption" aria-hidden="true">{t(KIND_MESSAGES[entry.kind])}</span>
          )}
          {row.layoutHint && <LayoutHintMark hint={row.layoutHint} description={layoutDescription} />}
          {row.layoutHint && <span className="storage-browser-layout-caption" title={layoutDescription} aria-hidden="true">
            {layoutDescription}
          </span>}
        </span>
        <EntryRecognition entry={entry} t={t} />
      </button>
      {copy && <>
        <button
          type="button"
          className="storage-browser-copy-entry__open"
          aria-label={t("storageBrowser.copy.openNamed", { name: entry.name.display })}
          aria-describedby={descriptionId}
          aria-disabled={!openable || disabled || undefined}
          title={copyDescription}
          tabIndex={tabIndex}
          onFocus={onFocus}
          onClick={onOpen}
          onKeyDown={(event) => { if (event.key === "Enter" || event.key === " ") event.stopPropagation(); }}
        >{t("storageBrowser.copy.open")}</button>
        <span className="storage-browser-copy-entry__description" id={descriptionId} title={copyDescription}>
          {action.description && <span>{formatStorageBrowserFact(action.description, t, formats)}</span>}
          {action.disabledReason && <span className="storage-browser-copy-entry__reason">{formatStorageBrowserFact(action.disabledReason, t, formats)}</span>}
        </span>
      </>}
    </div>
  );
}

function describeLayoutHint(hint: BrowserLayoutHint, t: Translate, formats: Formatters): string {
  return layoutHintFacts(hint).map((fact) => formatStorageBrowserFact(fact, t, formats)).join(" · ");
}

/** A secondary mark, never an interactive format/open control. */
function LayoutHintMark({ hint, description }: { hint: BrowserLayoutHint; description: string }) {
  const ambiguous = hint.formats.length > 1;
  return <span className="storage-browser-layout-mark" data-layout-hint-mark={ambiguous ? "ambiguous" : "single"}
    title={description} aria-hidden="true">
    <WorkbenchIcon name={ambiguous ? "dataFile" : formatIcon(hint.formats[0].formatId)} />
  </span>;
}

function actionDescription(action: StorageBrowserFileAction | null, t: Translate, formats: Formatters): string {
  return [action?.description, action?.disabledReason].filter((fact) => fact !== undefined)
    .map((fact) => formatStorageBrowserFact(fact, t, formats)).join(" · ");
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
  hdfsErasureCoded: "storageBrowser.kind.hdfsErasureCoded",
  hdfsEncryptionZone: "storageBrowser.kind.hdfsEncryptionZone",
};

/** The row's kind and whatever metadata native observed; nothing is invented for an absent field. */
function entryDescription(entry: BrowserEntry, t: Translate, formats: Formatters, includeSize = true): string {
  const parts = [t(KIND_MESSAGES[entry.kind])];
  if (includeSize && entry.size !== undefined) parts.push(formats.bytes(entry.size));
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
