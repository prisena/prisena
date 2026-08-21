export type PageKind = "file" | "schema" | "structure" | "query" | "plan";

export interface PageDefinition {
  id: string;
  title: string;
  detail: string;
  kind: PageKind;
}

export interface OpenPage extends PageDefinition {
  pinned: boolean;
  dirty: boolean;
}

export type PrototypePaneId = "pane-1" | "pane-2";

export interface PrototypePaneState {
  id: PrototypePaneId;
  pageIds: readonly string[];
  activePageId: string | null;
  previewPageId: string | null;
}

export interface PageTabPrototypeState {
  pages: Readonly<Record<string, OpenPage>>;
  panes: readonly PrototypePaneState[];
  activePaneId: PrototypePaneId;
}

export type PageTabPrototypeAction =
  | { type: "page/activate"; pageId: string }
  | { type: "page/open-preview"; pageId: string }
  | { type: "page/open-pinned"; pageId: string }
  | { type: "page/toggle-pin"; pageId: string }
  | { type: "page/close"; pageId: string }
  | {
      type: "page/move";
      pageId: string;
      targetPaneId: PrototypePaneId;
      targetIndex: number;
    }
  | {
      type: "page/move-to-new-pane";
      pageId: string;
      edge: "left" | "right";
    }
  | { type: "pane/activate"; paneId: PrototypePaneId }
  | { type: "workspace/reset" };

export const PAGE_CATALOG: readonly PageDefinition[] = [
  { id: "orders", title: "orders.parquet", detail: "File / Overview", kind: "file" },
  { id: "schema", title: "Schema · orders", detail: "File / Schema", kind: "schema" },
  { id: "row-groups", title: "Row Groups", detail: "File / Row Groups", kind: "structure" },
  { id: "column-12", title: "Column Chunk 12", detail: "Row Group 3 / Column 12", kind: "structure" },
  { id: "query", title: "Query.sql", detail: "Query / Draft", kind: "query" },
  { id: "plan", title: "Plan Map", detail: "Latest Run / Plan", kind: "plan" },
  { id: "customers", title: "customers.parquet", detail: "File / Overview", kind: "file" },
] as const;

const INITIAL_PAGE_IDS = ["orders", "schema", "query", "plan"] as const;

export function createInitialPageTabPrototypeState(): PageTabPrototypeState {
  const pages: Record<string, OpenPage> = {};
  for (const pageId of INITIAL_PAGE_IDS) {
    const definition = findPageDefinition(pageId);
    if (!definition) continue;
    pages[pageId] = {
      ...definition,
      pinned: pageId !== "plan",
      dirty: pageId === "query",
    };
  }

  return {
    pages,
    panes: [
      {
        id: "pane-1",
        pageIds: INITIAL_PAGE_IDS,
        activePageId: "plan",
        previewPageId: "plan",
      },
    ],
    activePaneId: "pane-1",
  };
}

export function pageTabPrototypeReducer(
  state: PageTabPrototypeState,
  action: PageTabPrototypeAction,
): PageTabPrototypeState {
  switch (action.type) {
    case "page/activate":
      return activatePage(state, action.pageId);
    case "page/open-preview":
      return openPreviewPage(state, action.pageId);
    case "page/open-pinned":
      return openPinnedPage(state, action.pageId);
    case "page/toggle-pin":
      return togglePagePin(state, action.pageId);
    case "page/close":
      return closePage(state, action.pageId);
    case "page/move":
      return movePage(state, action.pageId, action.targetPaneId, action.targetIndex);
    case "page/move-to-new-pane":
      return movePageToNewPane(state, action.pageId, action.edge);
    case "pane/activate":
      return state.panes.some((pane) => pane.id === action.paneId)
        ? { ...state, activePaneId: action.paneId }
        : state;
    case "workspace/reset":
      return createInitialPageTabPrototypeState();
  }
}

export function selectAllPages(state: PageTabPrototypeState): readonly OpenPage[] {
  return state.panes.flatMap((pane) => selectPanePages(state, pane.id));
}

export function selectPanePages(
  state: PageTabPrototypeState,
  paneId: PrototypePaneId,
): readonly OpenPage[] {
  const pane = state.panes.find((candidate) => candidate.id === paneId);
  if (!pane) return [];
  return pane.pageIds.flatMap((pageId) => {
    const page = state.pages[pageId];
    return page ? [page] : [];
  });
}

export function selectActivePane(state: PageTabPrototypeState): PrototypePaneState {
  return state.panes.find((pane) => pane.id === state.activePaneId) ?? state.panes[0];
}

export function selectActivePage(state: PageTabPrototypeState): OpenPage | null {
  const pane = selectActivePane(state);
  return pane?.activePageId ? state.pages[pane.activePageId] ?? null : null;
}

function findPageDefinition(pageId: string): PageDefinition | undefined {
  return PAGE_CATALOG.find((page) => page.id === pageId);
}

function findPageLocation(
  state: PageTabPrototypeState,
  pageId: string,
): { pane: PrototypePaneState; paneIndex: number; pageIndex: number } | null {
  for (let paneIndex = 0; paneIndex < state.panes.length; paneIndex += 1) {
    const pane = state.panes[paneIndex];
    const pageIndex = pane.pageIds.indexOf(pageId);
    if (pageIndex >= 0) return { pane, paneIndex, pageIndex };
  }
  return null;
}

function activatePage(state: PageTabPrototypeState, pageId: string): PageTabPrototypeState {
  const location = findPageLocation(state, pageId);
  if (!location) return state;
  return {
    ...state,
    activePaneId: location.pane.id,
    panes: state.panes.map((pane) =>
      pane.id === location.pane.id ? { ...pane, activePageId: pageId } : pane,
    ),
  };
}

function openPreviewPage(state: PageTabPrototypeState, pageId: string): PageTabPrototypeState {
  const existing = findPageLocation(state, pageId);
  if (existing) return activatePage(state, pageId);

  const definition = findPageDefinition(pageId);
  const activePane = selectActivePane(state);
  if (!definition || !activePane) return state;

  const pages = { ...state.pages };
  const previousPreviewId = activePane.previewPageId;
  if (previousPreviewId) delete pages[previousPreviewId];
  pages[pageId] = { ...definition, pinned: false, dirty: false };

  return {
    pages,
    activePaneId: activePane.id,
    panes: state.panes.map((pane) => {
      if (pane.id !== activePane.id) return pane;
      const pageIds = pane.pageIds.filter((id) => id !== previousPreviewId);
      return {
        ...pane,
        pageIds: [...pageIds, pageId],
        activePageId: pageId,
        previewPageId: pageId,
      };
    }),
  };
}

function openPinnedPage(state: PageTabPrototypeState, pageId: string): PageTabPrototypeState {
  const existing = findPageLocation(state, pageId);
  if (existing) {
    const page = state.pages[pageId];
    if (!page) return state;
    const pages = page.pinned
      ? state.pages
      : { ...state.pages, [pageId]: { ...page, pinned: true } };
    return {
      pages,
      activePaneId: existing.pane.id,
      panes: state.panes.map((pane) =>
        pane.id === existing.pane.id
          ? {
              ...pane,
              pageIds: normalizePageOrder(pane.pageIds, pane.previewPageId === pageId ? null : pane.previewPageId),
              activePageId: pageId,
              previewPageId: pane.previewPageId === pageId ? null : pane.previewPageId,
            }
          : pane,
      ),
    };
  }

  const definition = findPageDefinition(pageId);
  const activePane = selectActivePane(state);
  if (!definition || !activePane) return state;
  const pageIds = activePane.previewPageId
    ? insertAt(activePane.pageIds, pageId, activePane.pageIds.length - 1)
    : [...activePane.pageIds, pageId];
  return {
    pages: {
      ...state.pages,
      [pageId]: { ...definition, pinned: true, dirty: false },
    },
    activePaneId: activePane.id,
    panes: state.panes.map((pane) =>
      pane.id === activePane.id
        ? { ...pane, pageIds, activePageId: pageId }
        : pane,
    ),
  };
}

function togglePagePin(state: PageTabPrototypeState, pageId: string): PageTabPrototypeState {
  const location = findPageLocation(state, pageId);
  const page = state.pages[pageId];
  if (!location || !page) return state;

  if (!page.pinned) {
    return {
      pages: { ...state.pages, [pageId]: { ...page, pinned: true } },
      activePaneId: location.pane.id,
      panes: state.panes.map((pane) =>
        pane.id === location.pane.id
          ? { ...pane, activePageId: pageId, previewPageId: null }
          : pane,
      ),
    };
  }

  const pages = { ...state.pages, [pageId]: { ...page, pinned: false } };
  const previousPreviewId = location.pane.previewPageId;
  if (previousPreviewId && previousPreviewId !== pageId) delete pages[previousPreviewId];
  const pageIds = location.pane.pageIds
    .filter((id) => id !== previousPreviewId && id !== pageId)
    .concat(pageId);
  return {
    pages,
    activePaneId: location.pane.id,
    panes: state.panes.map((pane) =>
      pane.id === location.pane.id
        ? { ...pane, pageIds, activePageId: pageId, previewPageId: pageId }
        : pane,
    ),
  };
}

function closePage(state: PageTabPrototypeState, pageId: string): PageTabPrototypeState {
  const location = findPageLocation(state, pageId);
  if (!location) return state;

  const pages = { ...state.pages };
  delete pages[pageId];
  const pageIds = location.pane.pageIds.filter((id) => id !== pageId);
  const replacementId = location.pane.activePageId === pageId
    ? pageIds[Math.min(location.pageIndex, pageIds.length - 1)] ?? null
    : location.pane.activePageId;
  let panes = state.panes.map((pane) =>
    pane.id === location.pane.id
      ? {
          ...pane,
          pageIds,
          activePageId: replacementId,
          previewPageId: pane.previewPageId === pageId ? null : pane.previewPageId,
        }
      : pane,
  );
  if (pageIds.length === 0 && panes.length > 1) {
    panes = panes.filter((pane) => pane.id !== location.pane.id);
  }
  const activePaneId = panes.some((pane) => pane.id === state.activePaneId)
    ? state.activePaneId
    : panes[0].id;
  return { pages, panes, activePaneId };
}

function movePage(
  state: PageTabPrototypeState,
  pageId: string,
  targetPaneId: PrototypePaneId,
  targetIndex: number,
): PageTabPrototypeState {
  const source = findPageLocation(state, pageId);
  const targetPane = state.panes.find((pane) => pane.id === targetPaneId);
  const page = state.pages[pageId];
  if (!source || !targetPane || !page) return state;

  const pages = page.pinned
    ? state.pages
    : { ...state.pages, [pageId]: { ...page, pinned: true } };

  if (source.pane.id === targetPaneId) {
    const withoutPage = source.pane.pageIds.filter((id) => id !== pageId);
    const reordered = normalizePageOrder(
      insertAt(withoutPage, pageId, targetIndex),
      source.pane.previewPageId === pageId ? null : source.pane.previewPageId,
    );
    if (reordered.every((id, index) => id === source.pane.pageIds[index]) && page.pinned) {
      return activatePage(state, pageId);
    }
    return {
      pages,
      activePaneId: targetPaneId,
      panes: state.panes.map((pane) =>
        pane.id === targetPaneId
          ? {
              ...pane,
              pageIds: reordered,
              activePageId: pageId,
              previewPageId: pane.previewPageId === pageId ? null : pane.previewPageId,
            }
          : pane,
      ),
    };
  }

  const sourcePageIds = source.pane.pageIds.filter((id) => id !== pageId);
  const sourceActivePageId = source.pane.activePageId === pageId
    ? sourcePageIds[Math.min(source.pageIndex, sourcePageIds.length - 1)] ?? null
    : source.pane.activePageId;
  const targetPageIds = normalizePageOrder(
    insertAt(targetPane.pageIds, pageId, targetIndex),
    targetPane.previewPageId,
  );
  let panes = state.panes.map((pane) => {
    if (pane.id === source.pane.id) {
      return {
        ...pane,
        pageIds: sourcePageIds,
        activePageId: sourceActivePageId,
        previewPageId: pane.previewPageId === pageId ? null : pane.previewPageId,
      };
    }
    if (pane.id === targetPaneId) {
      return { ...pane, pageIds: targetPageIds, activePageId: pageId };
    }
    return pane;
  });
  if (sourcePageIds.length === 0) {
    panes = panes.filter((pane) => pane.id !== source.pane.id);
  }
  return { pages, panes, activePaneId: targetPaneId };
}

function movePageToNewPane(
  state: PageTabPrototypeState,
  pageId: string,
  edge: "left" | "right",
): PageTabPrototypeState {
  const source = findPageLocation(state, pageId);
  const page = state.pages[pageId];
  if (!source || !page || state.panes.length >= 2 || source.pane.pageIds.length <= 1) return state;

  const newPaneId: PrototypePaneId = source.pane.id === "pane-1" ? "pane-2" : "pane-1";
  const sourcePageIds = source.pane.pageIds.filter((id) => id !== pageId);
  const sourcePane: PrototypePaneState = {
    ...source.pane,
    pageIds: sourcePageIds,
    activePageId: source.pane.activePageId === pageId
      ? sourcePageIds[Math.min(source.pageIndex, sourcePageIds.length - 1)] ?? null
      : source.pane.activePageId,
    previewPageId: source.pane.previewPageId === pageId ? null : source.pane.previewPageId,
  };
  const newPane: PrototypePaneState = {
    id: newPaneId,
    pageIds: [pageId],
    activePageId: pageId,
    previewPageId: null,
  };
  return {
    pages: page.pinned
      ? state.pages
      : { ...state.pages, [pageId]: { ...page, pinned: true } },
    panes: edge === "left" ? [newPane, sourcePane] : [sourcePane, newPane],
    activePaneId: newPaneId,
  };
}

function normalizePageOrder(
  pageIds: readonly string[],
  previewPageId: string | null,
): readonly string[] {
  if (!previewPageId || !pageIds.includes(previewPageId)) return pageIds;
  return [...pageIds.filter((pageId) => pageId !== previewPageId), previewPageId];
}

function insertAt(
  pageIds: readonly string[],
  pageId: string,
  requestedIndex: number,
): readonly string[] {
  const index = Math.max(0, Math.min(Math.trunc(requestedIndex), pageIds.length));
  return [...pageIds.slice(0, index), pageId, ...pageIds.slice(index)];
}
