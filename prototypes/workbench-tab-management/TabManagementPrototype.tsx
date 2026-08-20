import {
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
} from "react";
import {
  PrototypeSwitcher,
  type PrototypeVariant,
} from "../PrototypeSwitcher";
import {
  NewPaneEdgeDrop,
  PaneDropSurface,
  SortablePageTab,
  WorkspaceTabDnd,
} from "./WorkspaceTabDnd";
import {
  createInitialPageTabPrototypeState,
  pageTabPrototypeReducer,
  selectActivePage,
  selectAllPages,
  selectPanePages,
  type OpenPage,
  type PageKind,
  type PageTabPrototypeState,
  type PrototypePaneId,
  type PrototypePaneState,
} from "./pageTabPrototypeState";

type VariantKey = "A" | "B" | "C";

interface PageManager {
  state: PageTabPrototypeState;
  pages: readonly OpenPage[];
  activeId: string | null;
  active: OpenPage | null;
  activate(id: string): void;
  close(id: string): void;
  openPreview(id: string): void;
  openPinned(id: string): void;
  togglePin(id: string): void;
  activatePane(paneId: PrototypePaneId): void;
  pagesForPane(paneId: PrototypePaneId): readonly OpenPage[];
  movePage(pageId: string, paneId: PrototypePaneId, index: number): void;
  movePageToNewPane(pageId: string, edge: "left" | "right"): void;
  reset(): void;
}

const VARIANTS: readonly PrototypeVariant<VariantKey>[] = [
  {
    key: "A",
    name: "Classic Editor Tabs",
    stance: "familiar horizontal tabs; preview state is encoded in title styling",
  },
  {
    key: "B",
    name: "Pinned + Preview",
    stance: "stable pages and the reusable preview slot are visibly separated",
  },
  {
    key: "C",
    name: "Open Pages Rail",
    stance: "vertical page management keeps long titles and large working sets readable",
  },
] as const;

export function TabManagementPrototype() {
  const [variantKey, setVariantKey] = useVariant();
  const [theme, setTheme] = useState<"light" | "dark">("dark");
  const manager = usePageManager();
  const variant = VARIANTS.find((item) => item.key === variantKey) ?? VARIANTS[0];

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    return () => {
      delete document.documentElement.dataset.theme;
    };
  }, [theme]);

  const moveVariant = useCallback((direction: -1 | 1) => {
    const index = VARIANTS.findIndex((item) => item.key === variant.key);
    const next = VARIANTS[(index + direction + VARIANTS.length) % VARIANTS.length];
    setVariantKey(next.key);
  }, [setVariantKey, variant.key]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target;
      if (target instanceof HTMLElement && target.closest("button, input, textarea, [contenteditable], [role='tab']")) return;
      if (event.key === "ArrowLeft") moveVariant(-1);
      if (event.key === "ArrowRight") moveVariant(1);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [moveVariant]);

  const previews = manager.pages.filter((page) => !page.pinned);
  const preview = previews[0] ?? null;

  return (
    <main className="tpm-prototype">
      <header className="tpm-header">
        <div>
          <span className="tpm-eyebrow">PROTOTYPE · BROWSER MOCK · THROWAWAY</span>
          <h1>Page-managed workbench tabs</h1>
          <p>Tabs represent open pages—not Sessions. Single-click previews; double-click pins.</p>
        </div>
        <div className="tpm-header__actions">
          <span>{manager.pages.length} open · {manager.state.panes.length} pane{manager.state.panes.length === 1 ? "" : "s"} · {previews.length ? `${previews.length} preview` : "no preview"}</span>
          <button type="button" onClick={() => setTheme((value) => value === "dark" ? "light" : "dark")}>
            {theme === "dark" ? "Light" : "Dark"} mode
          </button>
        </div>
      </header>

      <section className="tpm-frame" aria-labelledby="tpm-variant-heading">
        <div className="tpm-summary">
          <div>
            <span className="tpm-eyebrow">TAB MANAGEMENT ARRANGEMENT</span>
            <h2 id="tpm-variant-heading">{variant.key} — {variant.name}</h2>
            <p>{variant.stance}</p>
          </div>
          <div className="tpm-state" aria-label="Current page state">
            <span>Active <strong>{manager.active?.title ?? "Empty"}</strong></span>
            <span>Pinned <strong>{manager.pages.filter((page) => page.pinned).length}</strong></span>
            <span>Preview <strong>{preview?.title ?? "—"}</strong></span>
            <span>Panes <strong>{manager.state.panes.length} / 2</strong></span>
          </div>
        </div>

        <div className="tpm-scenarios" role="toolbar" aria-label="Page management scenarios">
          <span className="tpm-scenarios__label">PROTOTYPE CONTROLS</span>
          <button type="button" onClick={() => manager.openPreview("row-groups")}>Preview Row Groups</button>
          <button type="button" onClick={() => manager.openPreview("column-12")}>Preview Column 12</button>
          <button type="button" onClick={() => manager.openPinned("customers")}>Open customers pinned</button>
          <button type="button" disabled={!manager.active} onClick={() => manager.active && manager.togglePin(manager.active.id)}>
            {manager.active?.pinned ? "Unpin active" : "Pin active"}
          </button>
          <button type="button" disabled={!manager.active} onClick={() => manager.active && manager.close(manager.active.id)}>Close active</button>
          <button type="button" onClick={manager.reset}>Reset</button>
          {variant.key === "B" && <span className="tpm-scenarios__hint">Drag a tab to reorder, move across Panes, or create a Pane at an edge.</span>}
        </div>

        <div className="tpm-stage">
          {variant.key === "A" && <ClassicVariant manager={manager} />}
          {variant.key === "B" && <ManagedVariant manager={manager} />}
          {variant.key === "C" && <RailVariant manager={manager} />}
        </div>
      </section>

      <PrototypeSwitcher
        current={variant}
        onPrevious={() => moveVariant(-1)}
        onNext={() => moveVariant(1)}
        className="tpm-switcher"
      />
    </main>
  );
}

function ClassicVariant({ manager }: { manager: PageManager }) {
  return (
    <WorkbenchShell manager={manager} explorerMode="files">
      <div className="tpm-editor tpm-editor--classic">
        <TabStrip manager={manager} mode="classic" />
        <EditorToolbar active={manager.active} message="Preview pages are italic and replaced by the next single-click." />
        <PageCanvas page={manager.active} />
      </div>
    </WorkbenchShell>
  );
}

function ManagedVariant({ manager }: { manager: PageManager }) {
  return (
    <WorkbenchShell manager={manager} explorerMode="open-pages">
      <WorkspaceTabDnd
        onActivate={manager.activate}
        onMove={manager.movePage}
        onMoveToNewPane={manager.movePageToNewPane}
      >
        {({ dragging }) => (
          <div
            className={`tpm-managed-workspace ${manager.state.panes.length === 2 ? "is-split" : ""} ${dragging ? "is-dragging" : ""}`}
          >
            {manager.state.panes.map((pane, index) => (
              <ManagedPane
                key={pane.id}
                manager={manager}
                pane={pane}
                paneNumber={index + 1}
              />
            ))}
            {manager.state.panes.length === 1 && (
              <>
                <NewPaneEdgeDrop edge="left" />
                <NewPaneEdgeDrop edge="right" />
              </>
            )}
          </div>
        )}
      </WorkspaceTabDnd>
    </WorkbenchShell>
  );
}

function ManagedPane({
  manager,
  pane,
  paneNumber,
}: {
  manager: PageManager;
  pane: PrototypePaneState;
  paneNumber: number;
}) {
  const pages = manager.pagesForPane(pane.id);
  const pinned = pages.filter((page) => page.pinned);
  const preview = pages.find((page) => !page.pinned) ?? null;
  const active = pane.activePageId ? manager.state.pages[pane.activePageId] ?? null : null;
  const split = manager.state.panes.length === 2;

  return (
    <PaneDropSurface paneId={pane.id} index={pages.length} disabled={!split}>
      {({ ref, dropTarget }) => (
        <section
          className={`tpm-managed-pane ${manager.state.activePaneId === pane.id ? "is-active" : ""} ${dropTarget ? "is-drop-target" : ""}`}
          aria-label={`Pane ${paneNumber}`}
          onPointerDownCapture={() => manager.activatePane(pane.id)}
          onFocusCapture={() => manager.activatePane(pane.id)}
        >
          <div className="tpm-managed-navigation">
            <div className="tpm-managed-tabs">
              <div className="tpm-managed-tabs__pinned" role="tablist" aria-label={`Pane ${paneNumber} pinned pages`}>
                <span className="tpm-tab-section">PINNED</span>
                {pinned.map((page) => (
                  <ManagedPageTab
                    key={page.id}
                    page={page}
                    pane={pane}
                    manager={manager}
                    index={pane.pageIds.indexOf(page.id)}
                    pages={pages}
                  />
                ))}
              </div>
              <div className="tpm-managed-tabs__preview" role="tablist" aria-label={`Pane ${paneNumber} preview page`}>
                <span className="tpm-tab-section">PREVIEW</span>
                {preview
                  ? (
                      <ManagedPageTab
                        page={preview}
                        pane={pane}
                        manager={manager}
                        index={pane.pageIds.indexOf(preview.id)}
                        pages={pages}
                      />
                    )
                  : <span className="tpm-preview-empty">Single-click an Explorer item</span>}
              </div>
            </div>
            <nav className="tpm-compact-breadcrumb" aria-label={`Pane ${paneNumber} structural breadcrumb`}>
              <div>
                <span>File</span><i>/</i><span>{active?.detail ?? "No page"}</span><i>/</i><strong>{active?.title}</strong>
              </div>
              <div className="tpm-compact-breadcrumb__actions">
                <span className="tpm-pane-number">P{paneNumber}</span>
                <button
                  type="button"
                  aria-label="Move active page to a new right Pane"
                  title="Move active page to a new right Pane"
                  disabled={split || pages.length <= 1 || !active}
                  onClick={() => active && manager.movePageToNewPane(active.id, "right")}
                >
                  ◫
                </button>
                <button type="button" aria-label="More page actions">•••</button>
              </div>
            </nav>
          </div>
          <div
            ref={ref}
            className="tpm-managed-pane__content"
            data-workspace-pane-drop={pane.id}
            data-workspace-pane-index={pages.length}
          >
            <PageCanvas page={active} />
          </div>
        </section>
      )}
    </PaneDropSurface>
  );
}

function ManagedPageTab({
  page,
  pane,
  manager,
  index,
  pages,
}: {
  page: OpenPage;
  pane: PrototypePaneState;
  manager: PageManager;
  index: number;
  pages: readonly OpenPage[];
}) {
  const onKeyDown = (
    event: ReactKeyboardEvent<HTMLButtonElement>,
    dragging: boolean,
  ) => {
    if (dragging) return;
    if (event.altKey && event.shiftKey && (event.key === "ArrowLeft" || event.key === "ArrowRight")) {
      event.preventDefault();
      const targetIndex = index + (event.key === "ArrowLeft" ? -1 : 1);
      manager.movePage(page.id, pane.id, targetIndex);
      requestAnimationFrame(() => document
        .querySelector<HTMLButtonElement>(`[role='tab'][data-page-id='${page.id}']`)
        ?.focus());
      return;
    }
    let target: number | null = null;
    const current = pages.findIndex((candidate) => candidate.id === page.id);
    if (event.key === "ArrowRight") target = (current + 1) % pages.length;
    if (event.key === "ArrowLeft") target = (current - 1 + pages.length) % pages.length;
    if (event.key === "Home") target = 0;
    if (event.key === "End") target = pages.length - 1;
    if (target === null) return;
    event.preventDefault();
    manager.activate(pages[target].id);
    const tabSurface = event.currentTarget.closest(".tpm-managed-tabs");
    const targetId = pages[target].id;
    requestAnimationFrame(() => tabSurface
      ?.querySelector<HTMLButtonElement>(`[role='tab'][data-page-id='${targetId}']`)
      ?.focus());
  };

  return (
    <SortablePageTab
      pageId={page.id}
      paneId={pane.id}
      index={index}
      title={page.title}
    >
      {({ ref, handleRef, dragging, dropTarget }) => (
        <div
          ref={ref}
          data-workspace-tab-page={page.id}
          data-workspace-tab-pane={pane.id}
          data-workspace-tab-index={index}
          data-workspace-tab-title={page.title}
          className={`tpm-tab-item ${page.id === pane.activePageId ? "is-active" : ""} ${page.pinned ? "is-pinned" : "is-preview"} ${dragging ? "is-dragging" : ""} ${dropTarget ? "is-drop-target" : ""}`}
        >
          <button
            ref={handleRef}
            type="button"
            role="tab"
            data-page-id={page.id}
            aria-selected={page.id === pane.activePageId}
            aria-keyshortcuts="Alt+Shift+ArrowLeft Alt+Shift+ArrowRight"
            tabIndex={page.id === pane.activePageId ? 0 : -1}
            onClick={() => manager.activate(page.id)}
            onDoubleClick={() => manager.togglePin(page.id)}
            onKeyDown={(event) => onKeyDown(event, dragging)}
            title={`${page.title} · ${page.pinned ? "Pinned" : "Preview"} · drag or Alt+Shift+Arrow to move`}
          >
            <PageIcon kind={page.kind} />
            <span>{page.title}</span>
          </button>
          <button
            type="button"
            className={`tpm-tab-close ${page.dirty ? "is-dirty" : ""}`}
            aria-label={`Close ${page.title}${page.dirty ? " (unsaved)" : ""}`}
            onClick={(event) => {
              event.stopPropagation();
              manager.close(page.id);
            }}
          >
            {page.dirty && <span className="tpm-tab-dirty-mark" aria-hidden="true">●</span>}
            <span className="tpm-tab-close-mark" aria-hidden="true">×</span>
          </button>
        </div>
      )}
    </SortablePageTab>
  );
}

function RailVariant({ manager }: { manager: PageManager }) {
  const groups = useMemo(() => [
    { label: "INSPECTION", pages: manager.pages.filter((page) => ["file", "schema", "structure"].includes(page.kind)) },
    { label: "QUERY & RUN", pages: manager.pages.filter((page) => ["query", "plan"].includes(page.kind)) },
  ], [manager.pages]);
  return (
    <WorkbenchShell manager={manager} explorerMode="files">
      <aside className="tpm-page-rail" aria-label="Open Pages">
        <header><strong>OPEN PAGES</strong><span>{manager.pages.length}</span></header>
        {groups.map((group) => (
          <section key={group.label}>
            <h3>{group.label}</h3>
            {group.pages.map((page) => (
              <button
                type="button"
                key={page.id}
                className={page.id === manager.activeId ? "is-active" : ""}
                onClick={() => manager.activate(page.id)}
              >
                <PageIcon kind={page.kind} />
                <span><strong>{page.title}</strong><small>{page.detail}</small></span>
                <i>{page.dirty ? "●" : page.pinned ? "⌖" : "◌"}</i>
              </button>
            ))}
          </section>
        ))}
      </aside>
      <div className="tpm-editor tpm-editor--rail">
        <div className="tpm-active-page-bar">
          <PageIcon kind={manager.active?.kind ?? "file"} />
          <strong>{manager.active?.title ?? "No open page"}</strong>
          <span>{manager.active?.detail}</span>
          {manager.active && <button type="button" onClick={() => manager.close(manager.active!.id)}>×</button>}
        </div>
        <EditorToolbar active={manager.active} message="Best when page titles are long or the working set regularly exceeds one tab strip." />
        <PageCanvas page={manager.active} />
      </div>
    </WorkbenchShell>
  );
}

function WorkbenchShell({
  manager,
  explorerMode,
  children,
}: {
  manager: PageManager;
  explorerMode: "files" | "open-pages";
  children: React.ReactNode;
}) {
  return (
    <div className="tpm-workbench">
      <nav className="tpm-activity" aria-label="Activity">
        <button type="button" className="is-active" aria-label="Explorer">▱</button>
        <button type="button" aria-label="Search">⌕</button>
        <button type="button" aria-label="Run">▷</button>
        <button type="button" aria-label="Extensions">▦</button>
        <span />
        <button type="button" aria-label="Settings">⚙</button>
      </nav>
      <Explorer manager={manager} mode={explorerMode} />
      <div className="tpm-editor-host">{children}</div>
      <div className="tpm-status"><span>◇ prisena-demo.parquet</span><span>Mock · page-managed prototype</span><span>UTF-8</span></div>
    </div>
  );
}

function Explorer({ manager, mode }: { manager: PageManager; mode: "files" | "open-pages" }) {
  return (
    <aside className="tpm-explorer" aria-label="Explorer">
      <header><strong>EXPLORER</strong><button type="button" aria-label="More Explorer actions">•••</button></header>
      {mode === "open-pages" && (
        <section className="tpm-open-editors">
          <h3>OPEN PAGES <span>{manager.pages.length}</span></h3>
          {manager.pages.map((page) => (
            <button type="button" key={page.id} className={page.id === manager.activeId ? "is-active" : ""} onClick={() => manager.activate(page.id)}>
              <PageIcon kind={page.kind} /><span>{page.title}</span><i>{page.pinned ? "" : "P"}</i>
            </button>
          ))}
        </section>
      )}
      <section className="tpm-tree">
        <h3>TEST-DATA</h3>
        <TreeItem label="orders.parquet" icon="◇" active={manager.activeId === "orders"} onClick={() => manager.openPreview("orders")} onDoubleClick={() => manager.openPinned("orders")} />
        <TreeItem label="Schema" icon="S" indent active={manager.activeId === "schema"} onClick={() => manager.openPreview("schema")} onDoubleClick={() => manager.openPinned("schema")} />
        <TreeItem label="Row Groups" icon="#" indent active={manager.activeId === "row-groups"} onClick={() => manager.openPreview("row-groups")} onDoubleClick={() => manager.openPinned("row-groups")} />
        <TreeItem label="Column Chunk 12" icon="▥" indent active={manager.activeId === "column-12"} onClick={() => manager.openPreview("column-12")} onDoubleClick={() => manager.openPinned("column-12")} />
        <TreeItem label="customers.parquet" icon="◇" active={manager.activeId === "customers"} onClick={() => manager.openPreview("customers")} onDoubleClick={() => manager.openPinned("customers")} />
        <TreeItem label="Query.sql" icon=">_" active={manager.activeId === "query"} onClick={() => manager.openPreview("query")} onDoubleClick={() => manager.openPinned("query")} />
        <TreeItem label="Latest Run / Plan Map" icon="⌁" active={manager.activeId === "plan"} onClick={() => manager.openPreview("plan")} onDoubleClick={() => manager.openPinned("plan")} />
      </section>
      <p className="tpm-explorer-hint">Single-click preview · double-click pin</p>
    </aside>
  );
}

function TreeItem({ label, icon, indent, active, onClick, onDoubleClick }: {
  label: string;
  icon: string;
  indent?: boolean;
  active: boolean;
  onClick(): void;
  onDoubleClick(): void;
}) {
  return (
    <button type="button" className={`tpm-tree-item ${indent ? "is-indent" : ""} ${active ? "is-active" : ""}`} onClick={onClick} onDoubleClick={onDoubleClick}>
      <i>{icon}</i><span>{label}</span>
    </button>
  );
}

function TabStrip({ manager, mode }: { manager: PageManager; mode: "classic" }) {
  return (
    <div className={`tpm-tabs tpm-tabs--${mode}`} role="tablist" aria-label="Open pages">
      {manager.pages.map((page, index) => (
        <PageTab key={page.id} page={page} manager={manager} index={index} pages={manager.pages} />
      ))}
      <button className="tpm-tabs-more" type="button" aria-label="All open pages">⌄</button>
    </div>
  );
}

function PageTab({ page, manager, index, pages }: {
  page: OpenPage;
  manager: PageManager;
  index: number;
  pages: readonly OpenPage[];
}) {
  const onKeyDown = (event: ReactKeyboardEvent<HTMLButtonElement>) => {
    let target: number | null = null;
    if (event.key === "ArrowRight") target = (index + 1) % pages.length;
    if (event.key === "ArrowLeft") target = (index - 1 + pages.length) % pages.length;
    if (event.key === "Home") target = 0;
    if (event.key === "End") target = pages.length - 1;
    if (target === null) return;
    event.preventDefault();
    manager.activate(pages[target].id);
    const tabSurface = event.currentTarget.closest(".tpm-managed-tabs, .tpm-tabs");
    const targetId = pages[target].id;
    requestAnimationFrame(() => tabSurface
      ?.querySelector<HTMLButtonElement>(`[role='tab'][data-page-id='${targetId}']`)
      ?.focus());
  };
  const close = (event: ReactMouseEvent) => {
    event.stopPropagation();
    manager.close(page.id);
  };
  return (
    <div className={`tpm-tab-item ${page.id === manager.activeId ? "is-active" : ""} ${page.pinned ? "is-pinned" : "is-preview"}`}>
      <button
        type="button"
        role="tab"
        data-page-id={page.id}
        aria-selected={page.id === manager.activeId}
        tabIndex={page.id === manager.activeId ? 0 : -1}
        onClick={() => manager.activate(page.id)}
        onDoubleClick={() => manager.togglePin(page.id)}
        onKeyDown={onKeyDown}
        title={`${page.title} · ${page.pinned ? "Pinned" : "Preview"}`}
      >
        <PageIcon kind={page.kind} />
        <span>{page.title}</span>
      </button>
      <button
        type="button"
        className={`tpm-tab-close ${page.dirty ? "is-dirty" : ""}`}
        aria-label={`Close ${page.title}${page.dirty ? " (unsaved)" : ""}`}
        onClick={close}
      >
        {page.dirty && <span className="tpm-tab-dirty-mark" aria-hidden="true">●</span>}
        <span className="tpm-tab-close-mark" aria-hidden="true">×</span>
      </button>
    </div>
  );
}

function PageIcon({ kind }: { kind: PageKind }) {
  const icon = { file: "◇", schema: "S", structure: "#", query: ">_", plan: "⌁" }[kind];
  return <b className={`tpm-page-icon is-${kind}`} aria-hidden="true">{icon}</b>;
}

function EditorToolbar({ active, message }: { active: OpenPage | null; message: string }) {
  return (
    <div className="tpm-editor-toolbar">
      <div><span>File</span><i>/</i><span>{active?.detail ?? "No page"}</span><i>/</i><strong>{active?.title}</strong></div>
      <p>{message}</p>
      <div className="tpm-editor-actions"><button type="button" aria-label="Split editor">◫</button><button type="button" aria-label="More actions">•••</button></div>
    </div>
  );
}

function PageCanvas({ page }: { page: OpenPage | null }) {
  if (!page) {
    return <div className="tpm-empty"><strong>No open pages</strong><span>Open an item from Explorer.</span></div>;
  }
  return (
    <section className="tpm-canvas" aria-label={`${page.title} page`}>
      <header>
        <div><span className="tpm-eyebrow">{page.kind.toUpperCase()} PAGE · MOCK</span><h3>{page.title}</h3><p>{page.detail}</p></div>
        <div className="tpm-badges"><span>REV 9f2c</span><span>{page.pinned ? "PINNED" : "PREVIEW"}</span></div>
      </header>
      <div className="tpm-canvas-grid">
        <article className="tpm-overview-card"><span>ROWS</span><strong>1,248,000</strong><small>across 18 row groups</small></article>
        <article className="tpm-overview-card"><span>COLUMNS</span><strong>42</strong><small>37 leaf fields</small></article>
        <article className="tpm-overview-card"><span>COMPRESSED</span><strong>84.7 MiB</strong><small>ZSTD · 3.8× ratio</small></article>
        <article className="tpm-structure-card">
          <header><strong>Structure</strong><span>Evidence</span></header>
          {Array.from({ length: 7 }, (_, index) => (
            <div key={index}><i>{index % 2 ? "S" : "#"}</i><span>{index % 2 ? `payload.field_${index}` : `Row Group ${index}`}</span><em>{12_400 + index * 873} values</em></div>
          ))}
        </article>
        <article className="tpm-preview-card">
          <header><strong>Current data</strong><span>50-row preview</span></header>
          {Array.from({ length: 8 }, (_, row) => (
            <div key={row}>{Array.from({ length: 5 }, (_, col) => <span key={col}>r{row}c{col}</span>)}</div>
          ))}
        </article>
      </div>
    </section>
  );
}

function usePageManager(): PageManager {
  const [state, dispatch] = useReducer(
    pageTabPrototypeReducer,
    undefined,
    createInitialPageTabPrototypeState,
  );
  const pages = useMemo(() => selectAllPages(state), [state]);
  const active = useMemo(() => selectActivePage(state), [state]);

  const activate = useCallback((pageId: string) => {
    dispatch({ type: "page/activate", pageId });
  }, []);
  const openPreview = useCallback((pageId: string) => {
    dispatch({ type: "page/open-preview", pageId });
  }, []);
  const openPinned = useCallback((pageId: string) => {
    dispatch({ type: "page/open-pinned", pageId });
  }, []);
  const togglePin = useCallback((pageId: string) => {
    dispatch({ type: "page/toggle-pin", pageId });
  }, []);
  const close = useCallback((pageId: string) => {
    dispatch({ type: "page/close", pageId });
  }, []);
  const activatePane = useCallback((paneId: PrototypePaneId) => {
    dispatch({ type: "pane/activate", paneId });
  }, []);
  const pagesForPane = useCallback(
    (paneId: PrototypePaneId) => selectPanePages(state, paneId),
    [state],
  );
  const movePage = useCallback((
    pageId: string,
    targetPaneId: PrototypePaneId,
    targetIndex: number,
  ) => {
    dispatch({ type: "page/move", pageId, targetPaneId, targetIndex });
  }, []);
  const movePageToNewPane = useCallback((pageId: string, edge: "left" | "right") => {
    dispatch({ type: "page/move-to-new-pane", pageId, edge });
  }, []);
  const reset = useCallback(() => {
    dispatch({ type: "workspace/reset" });
  }, []);

  return {
    state,
    pages,
    activeId: active?.id ?? null,
    active,
    activate,
    close,
    openPreview,
    openPinned,
    togglePin,
    activatePane,
    pagesForPane,
    movePage,
    movePageToNewPane,
    reset,
  };
}

function useVariant(): [VariantKey, (key: VariantKey) => void] {
  const read = () => {
    const value = new URLSearchParams(window.location.search).get("variant");
    return value === "A" || value === "B" || value === "C" ? value : "B";
  };
  const [variant, setVariantState] = useState<VariantKey>(read);
  const setVariant = useCallback((key: VariantKey) => {
    const url = new URL(window.location.href);
    url.searchParams.set("variant", key);
    window.history.replaceState(null, "", url);
    setVariantState(key);
  }, []);
  return [variant, setVariant];
}
